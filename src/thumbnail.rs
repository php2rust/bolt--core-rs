//! Port of `src/Utils/ThumbnailHelper.php`: the path of a smaller copy of an
//! image.

use crate::configuration::Config;
use crate::support::arr;

/// How the image must be: `0` is a size that the caller does not give.
#[derive(Clone, Debug, Default)]
pub struct Thumbnail {
    /// The largest width.
    pub width: i64,
    /// The largest height.
    pub height: i64,
    /// What to do with an image of another form, such as `crop`.
    pub fit: Option<String>,
    /// The folder of the image, `None` for the public files.
    pub location: Option<String>,
    /// The quality of the JPEG file.
    pub quality: i64,
}

/// A size that is so large that only the other size counts.
const NO_LIMIT: i64 = 10_000;

impl Thumbnail {
    /// `parameters()`.
    fn parameters(&self, config: Option<&Config>) -> String {
        let setting = |path: &str, default: i64| {
            let value = config.and_then(|config| config.get(path));
            value.map_or(default, |value| arr::text(&value).parse().unwrap_or(0))
        };
        let (width, height) = match (self.width, self.height) {
            (0, 0) => (
                setting("general/thumbnails/default_thumbnail/0", 320),
                setting("general/thumbnails/default_thumbnail/1", 240),
            ),
            (0, height) => (NO_LIMIT, height),
            (width, 0) => (width, NO_LIMIT),
            sizes => sizes,
        };
        let quality = match self.quality {
            0 => setting("general/thumbnails/quality", 0),
            quality => quality,
        };
        let numbers = [width, height, quality]
            .into_iter()
            .filter(|number| *number != 0)
            .map(|number| number.to_string());
        let location = self.location.clone().filter(|name| name != "files");
        numbers
            .chain(self.fit.clone())
            .chain(location)
            .filter(|part| !part.is_empty() && part != "0")
            .collect::<Vec<_>>()
            .join("×")
    }

    /// `path()`.
    pub fn path(&self, filename: &str, config: Option<&Config>) -> String {
        if filename.is_empty() {
            return "/assets/images/placeholder.png".to_owned();
        }
        let filename = filename.strip_prefix('/').unwrap_or(filename);
        format!("/thumbs/{}/{filename}", self.parameters(config))
    }
}
