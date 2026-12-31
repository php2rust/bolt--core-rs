//! Port of `src/Controller/Images.php` and `src/Controller/Upload.php` of
//! `bolt/article` and `bolt/redactor`: the files for the text editors.

use php2rs_compatibility_tools::value::{PhpArray, Value, php_array};
use symfony_finder::{Finder, SplFileInfo};
use symfony_http_foundation::request_stack::RequestHandle;
use symfony_http_kernel::controller_resolver::Class;
use symfony_http_kernel::exception::Throwable;

use super::upload::{string, target};
use crate::controller::backend::deny_access_unless_granted;
use crate::controller::backend::files::location;
use crate::controller::{
    ASYNC_ZONE, Page, action, class as class_of, json, throwable, validate_csrf,
};
use crate::files::media::{self, IMAGES};
use crate::files::upload::{Handler, Refusal, largest, single};
use crate::rich_text::RichText;
use crate::site;
use crate::support::arr;
use crate::thumbnail::Thumbnail;
use crate::twig::text::bytes;

/// The files that Redactor offers. Article has the setting
/// `general/accept_file_types`.
const REDACTOR_FILES: [&str; 9] = [
    "doc", "docx", "txt", "pdf", "xls", "xlsx", "zip", "tgz", "gz",
];

/// What a user can choose or send.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Image,
    File,
    /// An image or another file.
    Any,
}

pub(super) fn classes() -> [Class; 4] {
    let list = |editor, name, kind| {
        action(name, Vec::new(), move |arguments| {
            list(&arguments.request()?, editor, kind)
        })
    };
    let upload = |editor, name, kind| {
        action(name, Vec::new(), move |arguments| {
            upload(&arguments.request()?, editor, kind)
        })
    };
    let class = |name: &str, methods| class_of(&format!("Bolt\\{name}"), Some(ASYNC_ZONE), methods);
    let lists = |editor| {
        vec![
            list(editor, "getImagesList", Kind::Image),
            list(editor, "getFilesList", Kind::File),
        ]
    };
    let (article, redactor) = (RichText::Article, RichText::Redactor);
    [
        class("Article\\Controller\\Images", lists(article)),
        class("Redactor\\Controller\\Images", lists(redactor)),
        class(
            "Article\\Controller\\Upload",
            vec![
                upload(article, "handleImageUpload", Kind::Image),
                upload(article, "handleFileUpload", Kind::File),
            ],
        ),
        class(
            "Redactor\\Controller\\Upload",
            vec![upload(redactor, "handleUpload", Kind::Any)],
        ),
    ]
}

/// An answer with an error, as the scripts of the editors read it.
fn refusal(message: &str, status: i64) -> Page {
    json(php_array!["error" => true, "message" => message], status)
}

fn is_authentic(request: &RequestHandle, editor: RichText) -> bool {
    validate_csrf(request, &format!("bolt_{}", editor.name())).is_ok()
}

/// The start of the address of an image in a text.
fn image_prefix(editor: RichText) -> Result<String, Throwable> {
    let settings = editor.settings().map_err(throwable)?;
    let size = arr::text_of(&arr::part(&settings, "image"), "thumbnail");
    Ok(format!("/thumbs/{size}/"))
}

/// `getImagesList()` and `getFilesList()`.
fn list(request: &RequestHandle, editor: RichText, kind: Kind) -> Page {
    deny_access_unless_granted("list_files:files", &Value::Null)?;
    if !is_authentic(request, editor) {
        return refusal("Invalid CSRF token", 403);
    }
    let name = string(request, "location", "files")?;
    // PHP asks only for the permission for the location `files`.
    deny_access_unless_granted(&format!("list_files:{name}"), &Value::Null)?;
    let site = site::current().map_err(throwable)?;
    let config = site.config();
    let extensions = match (kind, editor) {
        (Kind::Image, _) => IMAGES.map(str::to_owned).to_vec(),
        (_, RichText::Redactor) => REDACTOR_FILES.map(str::to_owned).to_vec(),
        (_, RichText::Article) => media::types(config, "general/accept_file_types"),
    };
    let files = files(&location(&name)?.folder, &extensions)
        .map_err(|error| throwable(error.to_thrown()))?;
    let prefix = image_prefix(editor)?;
    let mut entries = Vec::new();
    for file in files {
        let path = String::from_utf8_lossy(file.get_relative_pathname()).into_owned();
        let entry = if kind == Kind::Image {
            let thumbnail = Thumbnail {
                width: 400,
                height: 300,
                fit: Some("crop".to_owned()),
                ..Thumbnail::default()
            };
            php_array![
                "thumb" => thumbnail.path(&path, Some(config)),
                "url" => format!("{prefix}{path}"),
            ]
        } else {
            let length = file
                .get_size()
                .map_err(|error| throwable(error.to_thrown()))?;
            php_array![
                "title" => path.as_str(),
                "url" => format!("/files/{path}"),
                "size" => bytes(length, 1),
            ]
        };
        entries.push(entry.into());
    }
    json(PhpArray::list(entries), 200)
}

/// `findFiles()`: the files in the folder and in two levels below it.
fn files(folder: &str, extensions: &[String]) -> Result<Vec<SplFileInfo>, symfony_finder::Error> {
    let mut finder = Finder::new();
    finder
        .r#in(folder)?
        .depth("< 3")?
        .sort_by_type()
        .files()
        .name(format!("*.{{{}}}", extensions.join(",")));
    finder.get_iterator()?.collect()
}

/// `handleUpload()`.
fn upload(request: &RequestHandle, editor: RichText, kind: Kind) -> Page {
    deny_access_unless_granted("upload", &Value::Null)?;
    if !is_authentic(request, editor) {
        return refusal("Invalid CSRF token", 403);
    }
    let name = string(request, "location", "files")?;
    // PHP asks for no permission for the location, and takes a folder outside
    // of it.
    deny_access_unless_granted(&format!("managefiles:{name}"), &Value::Null)?;
    let path = string(request, "path", "")?;
    let folder = target(&location(&name)?.folder, &path).map_err(throwable)?;
    let Some(folder) = folder else {
        return refusal("You are not allowed to do that.", 400);
    };
    let site = site::current().map_err(throwable)?;
    let config = site.config();
    let accepted = match kind {
        Kind::Image => media::types(config, "general/accept_media_types"),
        Kind::File | Kind::Any => media::accepted_types(config),
    };
    let handler = Handler {
        folder: &folder,
        accepted: &accepted,
        config,
    };
    let sent = request.with(|request| request.files().all().clone());
    let sent = arr::isset(&sent, "file").cloned().unwrap_or_default();
    let sent = match sent {
        Value::Array(files) => files,
        file => PhpArray::list([file]),
    };
    match single(&sent).and_then(|file| handler.store(file)) {
        Ok(name) => {
            let extension = name.rsplit('.').next().unwrap_or_default();
            let is_image = match kind {
                Kind::Any => IMAGES.contains(&extension),
                kind => kind == Kind::Image,
            };
            let prefix = if is_image {
                image_prefix(editor)?
            } else {
                "/files/".to_owned()
            };
            let file = php_array!["url" => format!("{prefix}{name}"), "id" => 1];
            json(php_array!["filekey" => file], 200)
        }
        Err(Refusal::Rules(messages)) => refusal(&messages.join(", "), 400),
        Err(Refusal::Failure(_)) => {
            let largest = largest(config);
            let message = format!(
                "Ensure the upload does NOT exceed the maximum filesize of {largest}, and that \
                 the destination folder (on the webserver) is writable."
            );
            refusal(&message, 200)
        }
    }
}
