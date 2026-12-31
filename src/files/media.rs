//! Port of `src/Factory/MediaFactory.php`: the entries of the media library
//! for files.

use symfony_finder::SplFileInfo;
use symfony_http_kernel::exception::{HttpArgs, HttpException, Throwable};

use crate::configuration::Config;
use crate::controller::throwable;
use crate::entity::{Entity, Media, Outcome, dates};
use crate::files::{FileLocation, relative};
use crate::repository;
use crate::services::Services;
use crate::support::arr;

/// The types of files that are images.
const IMAGES: [&str; 7] = ["gif", "png", "jpg", "jpeg", "svg", "webp", "avif"];

/// Whether a user can add files with this extension.
pub fn accepted_types(config: &Config) -> Vec<String> {
    let types = |path| arr::cast(&config.get(path).unwrap_or_default());
    [
        types("general/accept_media_types"),
        types("general/accept_file_types"),
    ]
    .iter()
    .flat_map(|types| types.values().map(arr::text).collect::<Vec<_>>())
    .collect()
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
        && let Ok(size) = imagesize::size(String::from_utf8_lossy(file.get_pathname()).as_ref())
    {
        media.write("width", i64::try_from(size.width).unwrap_or(i64::MAX))?;
        media.write("height", i64::try_from(size.height).unwrap_or(i64::MAX))?;
    }
    Ok(())
}
