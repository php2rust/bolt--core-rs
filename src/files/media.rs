//! Port of `src/Factory/MediaFactory.php`: the entries of the media library
//! for files.

use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;

use symfony_finder::SplFileInfo;
use symfony_http_kernel::exception::{HttpArgs, HttpException, Throwable};
use xml::attribute::OwnedAttribute;
use xml::reader::{EventReader, XmlEvent};

use crate::configuration::Config;
use crate::controller::throwable;
use crate::entity::{Entity, Media, Outcome, dates};
use crate::files::{FileLocation, relative};
use crate::repository;
use crate::services::Services;
use crate::support::arr;

/// The types of files that are images.
pub const IMAGES: [&str; 7] = ["gif", "png", "jpg", "jpeg", "svg", "webp", "avif"];

/// The extensions in a setting.
pub fn types(config: &Config, path: &str) -> Vec<String> {
    let types = arr::cast(&config.get(path).unwrap_or_default());
    types.values().map(arr::text).collect()
}

/// The extensions of the files that a user can add.
pub fn accepted_types(config: &Config) -> Vec<String> {
    let mut accepted = types(config, "general/accept_media_types");
    accepted.extend(types(config, "general/accept_file_types"));
    accepted
}

/// `isImage()`.
pub fn is_image(media: &Media) -> Outcome<bool> {
    let kind = arr::text(&media.read("type")?);
    Ok(IMAGES.contains(&kind.as_str()))
}

/// `createOrUpdateMedia()`: the entry for a file, which is not stored yet.
pub fn of_file(
    services: &Services,
    config: &Config,
    location: &FileLocation,
    file: &SplFileInfo,
) -> Result<Media, Throwable> {
    let extension = String::from_utf8_lossy(file.get_extension()).into_owned();
    let media = entry(services, location, file).map_err(throwable)?;
    if !accepted_types(config).contains(&extension) {
        let message = format!("{extension} files are not accepted");
        return Err(HttpException::unsupported_media_type(HttpArgs::message(message)).throwable());
    }
    describe(services, &media, file, &extension).map_err(throwable)?;
    Ok(media)
}

fn entry(services: &Services, location: &FileLocation, file: &SplFileInfo) -> Outcome<Media> {
    let folder = String::from_utf8_lossy(file.get_path());
    let path = relative(&format!("{folder}/"), &location.folder)?;
    let filename = String::from_utf8_lossy(file.get_filename()).into_owned();
    let found = repository::media::at(services.manager(), location.key, &path, &filename)?;
    if let Some(media) = found {
        return Ok(media);
    }
    let media = Media::new()?;
    media.write("filename", filename)?;
    media.set_path(&path)?;
    media.write("location", location.key)?;
    Ok(media)
}

fn describe(
    services: &Services,
    media: &Media,
    file: &SplFileInfo,
    extension: &str,
) -> Outcome<()> {
    // `Carbon::createFromTimestamp()`: a time in UTC.
    let date = |seconds: i64| dates::parse(&format!("@{seconds}"));
    let failed = |error: symfony_finder::Error| error.to_thrown();
    media.set_kind(extension)?;
    media.write("modifiedAt", date(file.get_m_time().map_err(failed)?)?)?;
    media.write("createdAt", date(file.get_c_time().map_err(failed)?)?)?;
    media.write("filesize", file.get_size().map_err(failed)?)?;
    let filename = String::from_utf8_lossy(file.get_filename()).into_owned();
    media.write("title", filename)?;
    let author = services.user().map(|user| user.value());
    media.write("author", author.unwrap_or_default())?;
    if is_image(media)?
        && let Some((width, height)) = size(Path::new(
            String::from_utf8_lossy(file.get_pathname()).as_ref(),
        ))
    {
        media.write("width", i64::try_from(width).unwrap_or(i64::MAX))?;
        media.write("height", i64::try_from(height).unwrap_or(i64::MAX))?;
    }
    Ok(())
}

/// `getimagesize()`: the width and the height of an image.
fn size(path: &Path) -> Option<(usize, usize)> {
    if let Ok(size) = imagesize::size(path) {
        return Some((size.width, size.height));
    }
    drawing_size(BufReader::new(File::open(path).ok()?))
}

/// The size of an SVG file. As PHP does, it reads only whole numbers with or
/// without a unit, and does not look at `viewBox`. The file must start with a
/// tag, without a space before it.
pub fn drawing_size(mut contents: impl BufRead) -> Option<(usize, usize)> {
    if contents.fill_buf().ok()?.first() != Some(&b'<') {
        return None;
    }
    let side = |attributes: &[OwnedAttribute], name: &str| {
        let attribute = attributes
            .iter()
            .find(|attribute| attribute.name.local_name == name)?;
        let value = attribute
            .value
            .trim_end_matches(|c: char| c.is_ascii_alphabetic());
        value
            .bytes()
            .all(|byte| byte.is_ascii_digit())
            .then(|| value.parse().ok())?
    };
    for event in EventReader::new(contents) {
        if let XmlEvent::StartElement {
            name, attributes, ..
        } = event.ok()?
        {
            let is_drawing = name.local_name.eq_ignore_ascii_case("svg");
            let dimensions = (side(&attributes, "width")?, side(&attributes, "height")?);
            return is_drawing.then_some(dimensions);
        }
    }
    None
}
