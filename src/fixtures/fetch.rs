//! Port of `src/DataFixtures/ImageFetchFixtures.php`: images from the server of
//! Bolt.

use std::fs::{self, File};
use std::io::{self, Error};
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use doctrine_fixtures::{Fixture, Manager, References};
use php2rs_compatibility_tools::value::{PhpArray, Thrown, Value, ops};
use symfony_console::helper::progress_bar::ProgressBar;
use symfony_console::output::console_output::ConsoleOutput;
use symfony_console::output::shared_output::SharedOutput;
use symfony_http_client::callback::Callback;
use symfony_http_client::{HttpClient, HttpClientInterface as _};
use zip::ZipArchive;

use crate::entity::Outcome;
use crate::fixtures::{IMAGE_FETCH, random_records};
use crate::site;
use crate::support::arr;

const URL: &str = "https://placeholder.boltcms.io/getfiles";
/// A site with more images than this needs no others.
const MAX_AMOUNT: usize = 50;
/// The file has about 9 MB, which is 80 percent of the progress.
const BYTES_PER_PERCENT: i64 = 112_500;

pub(super) struct ImageFetchFixtures;

/// Unpacks a file into a folder. A name that points out of the folder is an
/// error.
fn unpack(file: &Path, folder: &Path) -> io::Result<()> {
    let mut archive = ZipArchive::new(File::open(file)?).map_err(Error::other)?;
    archive.extract(folder).map_err(Error::other)
}

fn failed_file(error: &Error) -> Thrown {
    Thrown::new("RuntimeException", error.to_string(), 0)
}

fn fetch(folder: &Path) -> Outcome<()> {
    let options = site::current()?.config().get("general/curl_options");
    let mut options = options.as_ref().map_or_default(arr::cast);
    fs::create_dir_all(folder).map_err(|error| failed_file(&error))?;
    let output = SharedOutput::new(Arc::new(Mutex::new(ConsoleOutput::default())));
    let mut progress = ProgressBar::new(output.clone(), 100, 0.04);
    progress.set_redraw_frequency(Some(5));
    let progress = Arc::new(Mutex::new(progress));
    let shown = Arc::clone(&progress);
    let on_progress = Callback::object(move |arguments| {
        let loaded = arguments.first().map_or(0, ops::to_int);
        if loaded > 0 {
            let step = (loaded + BYTES_PER_PERCENT / 2) / BYTES_PER_PERCENT;
            let mut progress = shown.lock().unwrap_or_else(PoisonError::into_inner);
            // An error of the output is not one of the client.
            drop(progress.set_progress(step));
        }
        Ok(Value::Null)
    });
    options.insert("on_progress", on_progress);
    let failed = |error: symfony_http_client::Exception| {
        Thrown::new(error.class(), error.message().clone(), 0)
    };
    let client = HttpClient::create(PhpArray::new(), 6, 50).map_err(failed)?;
    let response = client.request("GET", URL.as_bytes(), options);
    let archive = response.and_then(|response| response.get_content(true));
    let archive = archive.map_err(failed)?;
    let file = folder.join("placeholders.zip");
    fs::write(&file, archive.as_bytes()).map_err(|error| failed_file(&error))?;
    let mut progress = progress.lock().unwrap_or_else(PoisonError::into_inner);
    let shown = progress.finish();
    shown.map_err(symfony_console::exception::ConsoleError::into_thrown)?;
    unpack(&file, folder).map_err(|error| failed_file(&error))?;
    let shown = output.with(|output| output.writeln(""));
    shown.map_err(symfony_console::exception::ConsoleError::into_thrown)
}

impl Fixture for ImageFetchFixtures {
    fn class(&self) -> &str {
        IMAGE_FETCH
    }

    fn groups(&self) -> &[&str] {
        &["with-images"]
    }

    fn load(&self, _manager: &Manager, _references: &References) -> Outcome<()> {
        let folder = site::current()?.config().paths().resolve("files")?;
        if random_records::images(&folder)?.len() > MAX_AMOUNT {
            return Ok(());
        }
        fetch(&Path::new(&folder).join("stock"))
    }
}

#[cfg(test)]
mod tests {
    use std::fs::{self, File};
    use std::io::Write as _;

    use rstest::rstest;
    use tempfile::tempdir;
    use zip::ZipWriter;
    use zip::write::SimpleFileOptions;

    use super::unpack;

    #[rstest]
    #[case::in_a_folder("stock/photo.jpg", true)]
    #[case::out_of_the_folder("../../photo.jpg", false)]
    fn unpacks_only_into_its_folder(#[case] name: &str, #[case] is_unpacked: bool) {
        let folder = tempdir().unwrap();
        let archive = folder.path().join("images.zip");
        let mut writer = ZipWriter::new(File::create(&archive).unwrap());
        let options = SimpleFileOptions::default();
        writer.start_file(name, options).unwrap();
        writer.write_all(b"image").unwrap();
        writer.finish().unwrap();
        let target = folder.path().join("one/two");
        fs::create_dir_all(&target).unwrap();
        let result = unpack(&archive, &target);
        let found = target.join(name).exists();
        assert_eq!((result.is_ok(), found), (is_unpacked, is_unpacked));
    }
}
