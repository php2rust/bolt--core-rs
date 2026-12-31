//! What Bolt uses of `siriusphp/upload`: the rules for a file that a user
//! sends, and its place in the files of the site.

use std::fs::OpenOptions;
use std::io::{ErrorKind, Write as _};
use std::path::{Path as FilePath, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use php2rs_compatibility_tools::value::PhpArray;
use symfony_filesystem::Path;
use symfony_http_foundation::file_bag::uploaded_file;
use symfony_http_foundation::uploaded_file::UploadedFile;

use crate::configuration::Config;
use crate::support::slugify::{Characters, slugify};
use crate::twig::text::bytes;

/// The error code of a file that arrived.
const ARRIVED: i64 = 0;

/// Why a file is not in the files of the site.
#[derive(Debug, thiserror::Error)]
pub enum Refusal {
    /// The file does not obey the rules. The texts are HTML, as in Bolt.
    #[error("{}", .0.join(", "))]
    Rules(Vec<String>),
    /// Something else is wrong with the file or with the folder.
    #[error("{0}")]
    Failure(String),
}

/// `Handler`: where a file goes, and which files may go there.
pub struct Handler<'a> {
    /// The folder. It does not have to be there.
    pub folder: &'a str,
    /// The extensions, without a dot.
    pub accepted: &'a [String],
    /// The settings of the site.
    pub config: &'a Config,
}

/// The largest size as a text, such as `8 MB`.
pub fn largest(config: &Config) -> String {
    bytes(config.max_upload(), 1)
}

/// The one file of a request.
pub fn single(files: &PhpArray) -> Result<&UploadedFile, Refusal> {
    let mut found = files.values();
    match (found.next().and_then(uploaded_file), found.next()) {
        (Some(file), None) => Ok(file),
        _ => Err(Refusal::Failure("Send one file.".to_owned())),
    }
}

/// `sanitiseFilename()`: the name that a file gets in the files of the site.
pub fn clean_name(name: &str) -> String {
    let text = |part: &[u8]| String::from_utf8_lossy(part).into_owned();
    let extension = text(&Path::get_extension(name.as_bytes(), false));
    let name = Path::get_filename_without_extension(name.as_bytes(), None);
    format!(
        "{}.{}",
        slugify(&text(&name), Characters::AnyCase, "-"),
        slugify(&extension, Characters::LettersAndDigits, "-"),
    )
}

/// `sanitizeSvgContent()`: a drawing without scripts and without addresses of
/// other sites, `None` when the file is not a drawing. Bolt uses
/// `enshrined/svg-sanitize` for this, so that the text is not the same.
fn clean_drawing(contents: &[u8]) -> Option<Vec<u8>> {
    let mut clean = Vec::new();
    let mut filter = svg_hush::Filter::new();
    filter.set_data_url_filter(svg_hush::data_url_filter::allow_standard_images);
    filter.filter(contents, &mut clean).ok()?;
    (!clean.is_empty()).then_some(clean)
}

impl Handler<'_> {
    /// `process()`: puts the file in the folder, and gives its name there.
    pub fn store(&self, file: &UploadedFile) -> Result<String, Refusal> {
        let path = file.file().get_pathname();
        let unreadable = || {
            let path = String::from_utf8_lossy(path.as_ref());
            Refusal::Failure(format!(
                "The \"{path}\" file does not exist or is not readable."
            ))
        };
        if file.get_error() != ARRIVED {
            return Err(unreadable());
        }
        let contents = php2rs_compatibility_tools::value::path::to_path(path.as_ref());
        let contents = contents
            .and_then(|path| std::fs::read(path).ok())
            .ok_or_else(unreadable)?;
        let name = clean_name(&file.get_client_original_name().to_string_lossy());
        let contents = self.check(&name, contents).map_err(Refusal::Rules)?;
        self.write(&name, &contents)
            .map_err(|error| Refusal::Failure(error.to_string()))
    }

    /// The rules. Each rule that the file does not obey gives a text.
    fn check(&self, name: &str, contents: Vec<u8>) -> Result<Vec<u8>, Vec<String>> {
        let mut messages = Vec::new();
        let refusal = "The file for field 'Upload file' was <u>not</u> uploaded.";
        let extension = name.rsplit('.').next().unwrap_or_default();
        let is_accepted = |accepted: &String| accepted.trim().eq_ignore_ascii_case(extension);
        if !self.accepted.iter().any(is_accepted) {
            let accepted = self.accepted.join("</code>, <code>");
            messages.push(format!(
                "{refusal} It should be a valid file type. Allowed are <code>{accepted}."
            ));
        }
        let size = i64::try_from(contents.len()).unwrap_or(i64::MAX);
        if !(1..=self.config.max_upload()).contains(&size) {
            let largest = largest(self.config);
            messages.push(format!(
                "{refusal} The upload can have a maximum filesize of <b>{largest}</b>."
            ));
        }
        let contents = if extension == "svg" {
            clean_drawing(&contents).unwrap_or_else(|| {
                let message = "The SVG-file could not be sanitized automatically, \
                    is it a valid SVG-file?";
                messages.push(message.to_owned());
                Vec::new()
            })
        } else {
            contents
        };
        if messages.is_empty() {
            Ok(contents)
        } else {
            Err(messages)
        }
    }

    /// `moveUploadedFile()`. A file with the same name stays as it is: the new
    /// one gets the time in its name.
    fn write(&self, name: &str, contents: &[u8]) -> std::io::Result<String> {
        let folder = PathBuf::from(self.folder);
        std::fs::create_dir_all(&folder)?;
        let create = |path: &FilePath| OpenOptions::new().write(true).create_new(true).open(path);
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        let time = now.unwrap_or_default().as_secs();
        let (name, mut file) = match create(&folder.join(name)) {
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                let name = format!("{time}_{name}");
                let file = create(&folder.join(&name))?;
                (name, file)
            }
            file => (name.to_owned(), file?),
        };
        if let Err(error) = file.write_all(contents) {
            std::fs::remove_file(folder.join(&name))?;
            return Err(error);
        }
        Ok(name)
    }
}
