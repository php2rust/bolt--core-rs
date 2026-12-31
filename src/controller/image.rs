//! Port of `src/Controller/ImageController.php`: the smaller copies of images,
//! such as `/thumbs/320×240×80×crop/kitten.jpg`.

use php2rs_compatibility_tools::value::datetime::{DateTimeImmutable, TimeZone};
use php2rs_compatibility_tools::value::numeric::is_numeric;
use php2rs_compatibility_tools::value::{Thrown, Value, ops};
use symfony_filesystem::{Error as FileError, Filesystem};
use symfony_http_foundation::header_bag::ResponseHeaderBag;
use symfony_http_foundation::request_stack::RequestHandle;
use symfony_http_foundation::response::Response;
use symfony_http_kernel::controller::{Parameter, ResponseHandle};
use symfony_http_kernel::controller_resolver::{ClassRegistry, DeclarationError};
use symfony_http_kernel::exception::to_thrown;

use crate::configuration::Config;
use crate::controller::backend::services;
use crate::controller::{Page, action, class, foundation, throwable};
use crate::entity::Outcome;
use crate::files::{canonicalize, failed, relative};
use crate::image::{self, Picture};
use crate::site;
use crate::support::arr;

const CLASS: &str = "Bolt\\Controller\\ImageController";
const EXTENSIONS: [&str; 7] = ["gif", "png", "jpg", "jpeg", "svg", "avif", "webp"];
/// The names of the ways to fit an image in a size of another form.
const FITS: [&str; 5] = ["contain", "max", "fill", "stretch", "crop"];
/// How long a browser can keep a copy, in seconds: one year.
const MAX_AGE: i64 = 31_536_000;

pub(super) fn declare(classes: &mut ClassRegistry) -> Result<(), DeclarationError> {
    let parameters = ["paramString", "filename"].map(Parameter::new);
    let thumbnail = action("thumbnail", parameters.into(), |arguments| {
        thumbnail(
            &arguments.request()?,
            &arguments.text(1),
            &arguments.text(2),
        )
    });
    classes.declare_class(class(CLASS, None, vec![thumbnail]))
}

fn thumbnail(request: &RequestHandle, parameters: &str, filename: &str) -> Page {
    let site = site::current().map_err(throwable)?;
    let config = site.config();
    let query = |name: &str| {
        let value = request.with(|request| arr::isset(request.query().all(), name).cloned());
        value.map(|value| arr::text(&value))
    };
    let asked = query("location").unwrap_or_else(|| "files".to_owned());
    let filename = folder(config, &asked)
        .filter(|_| is_image(filename))
        .and_then(|folder| {
            let path = canonicalize(&folder, filename).ok()?;
            relative(&path, &folder).ok()
        });
    let Some(filename) = filename else {
        return error_image(config);
    };
    let wanted = Wanted::of_text(parameters, config);
    let path = query("path").map(|path| format!("{path}/{filename}"));
    let original = Original {
        name: path.as_deref().unwrap_or(&filename),
        config,
        wanted: &wanted,
    };
    let is_there = folder(config, &wanted.location)
        .is_some_and(|folder| std::path::Path::new(&folder).join(&filename).is_file());
    let answer = original.copy().map_err(throwable)?;
    match answer {
        Some(copy) if is_there => {
            // As in PHP, the page does not say that it could not save the copy.
            let _ = save(config, &wanted, &filename, &copy);
            if is_svg(&filename) {
                return file(copy, "image/svg+xml", false);
            }
            let kind = image::media_type(&copy);
            file(copy, kind, true)
        }
        _ => error_image(config),
    }
}

/// `getPath()`: the folder of a location. In PHP a name that is not a location
/// is a path in the folder of the site; the port does not read from there.
fn folder(config: &Config, location: &str) -> Option<String> {
    config.paths().raw(location)?;
    config.paths().resolve(location).ok()
}

fn is_image(filename: &str) -> bool {
    extension(filename)
        .is_some_and(|extension| EXTENSIONS.contains(&extension.to_lowercase().as_str()))
}

fn is_svg(filename: &str) -> bool {
    extension(filename) == Some("svg")
}

/// `pathinfo($filename, PATHINFO_EXTENSION)`.
fn extension(filename: &str) -> Option<&str> {
    let name = filename.rsplit('/').next()?;
    name.rsplit_once('.').map(|(_, extension)| extension)
}

/// The original image of a copy.
struct Original<'a> {
    name: &'a str,
    config: &'a Config,
    wanted: &'a Wanted,
}

impl Original<'_> {
    /// `buildImage()`: the file with the copy, `None` when there is no
    /// original.
    fn copy(&self) -> Outcome<Option<Vec<u8>>> {
        let is_outside = self.name.split(['/', '\\']).any(|part| part == "..");
        let Some(folder) = folder(self.config, &self.wanted.location).filter(|_| !is_outside)
        else {
            return Ok(None);
        };
        let path = std::path::Path::new(&folder).join(self.name.trim_start_matches('/'));
        if is_svg(self.name) {
            return Ok(std::fs::read(path).ok());
        }
        // Glide has no location in this path, so that it can take the copy of
        // an image with the same name in another location.
        let cached = services()
            .map_err(|error| to_thrown(&*error))?
            .cache_folder()
            .join("thumbnails")
            .join(&self.wanted.location)
            .join(self.name.trim_start_matches('/'))
            .join(self.wanted.folder());
        if let Ok(copy) = std::fs::read(&cached) {
            return Ok(Some(copy));
        }
        let Ok(original) = std::fs::read(path) else {
            return Ok(None);
        };
        let copy = self.wanted.apply(&original).map_err(|error| {
            let class = "Intervention\\Image\\Exceptions\\ImageDecoderException";
            Thrown::new(class, error.to_string(), 0)
        })?;
        Filesystem
            .dump_file(cached.as_os_str().as_encoded_bytes(), &copy)
            .map_err(|error| failed(&error))?;
        Ok(Some(copy))
    }
}

/// `saveThumb()`: writes the copy in the public folder, so that the web server
/// can send it the next time.
fn save(config: &Config, wanted: &Wanted, filename: &str, copy: &[u8]) -> Result<(), FileError> {
    let is_on = config.get("general/thumbnails/save_files");
    if is_on.is_some_and(|is_on| !is_on.is_truthy()) {
        return Ok(());
    }
    let Some(folder) = folder(config, "thumbs") else {
        return Ok(());
    };
    let mode = |name: &str, default: u32| {
        let mode = config.get(&format!("general/filepermissions/{name}"));
        mode.and_then(|mode| u32::try_from(ops::to_int(&mode)).ok())
            .unwrap_or(default)
    };
    let path = std::path::Path::new(&folder)
        .join(wanted.folder())
        .join(filename);
    if let Some(parent) = path.parent() {
        Filesystem.mkdir(
            parent.as_os_str().as_encoded_bytes(),
            mode("folders", 0o775),
        )?;
    }
    let path = path.as_os_str().as_encoded_bytes();
    Filesystem.dump_file(path, copy)?;
    Filesystem.chmod(&[path], mode("files", 0o664), 0)
}

/// What the address asks for: `parseParameters()`.
#[derive(Debug, PartialEq, Eq)]
struct Wanted {
    width: i64,
    height: i64,
    quality: u8,
    fit: String,
    location: String,
}

impl Wanted {
    fn of_text(text: &str, config: &Config) -> Self {
        let text = with_signs(text);
        let raw: Vec<&str> = text.split('×').collect();
        let number = |index: usize, default: i64| {
            raw.get(index)
                .filter(|number| is_numeric(number.as_bytes()))
                .map_or(default, |number| ops::to_int(&Value::from(*number)))
        };
        let cropping = || {
            let cropping = config.get("general/thumbnails/default_cropping");
            cropping.map_or_else(|| "default".to_owned(), |cropping| arr::text(&cropping))
        };
        let mut wanted = Self {
            width: number(0, 400),
            height: number(1, 300),
            quality: raw.get(2).and_then(|text| quality(text)).unwrap_or(80),
            fit: raw.get(2).map_or_else(cropping, |fit| (*fit).to_owned()),
            location: "files".to_owned(),
        };
        let fit = raw.get(3).map(|fit| parse_fit(fit));
        match (fit, raw.get(4)) {
            (Some(fit), Some(location)) => {
                fit.clone_into(&mut wanted.fit);
                (*location).clone_into(&mut wanted.location);
            }
            (Some(fit), None) if FITS.iter().any(|name| fit.starts_with(name)) => {
                fit.clone_into(&mut wanted.fit);
            }
            (Some(_), None) => raw[3].clone_into(&mut wanted.location),
            (None, _) => {}
        }
        wanted
    }

    /// `parameterPath()`: the name of the folder with these copies.
    fn folder(&self) -> String {
        let Self {
            width,
            height,
            quality,
            fit,
            location,
        } = self;
        format!("{width}_{height}_{quality}_{fit}_{location}")
    }

    fn apply(&self, original: &[u8]) -> Result<Vec<u8>, image::Error> {
        let mut picture = Picture::read(original)?;
        picture.resize(self.width, self.height, &self.fit)?;
        picture.write(self.quality)
    }
}

/// Changes the `x` between two numbers, or a number and a letter, to `×`.
fn with_signs(text: &str) -> String {
    let letters: Vec<char> = text.chars().collect();
    let mut signs = String::with_capacity(text.len());
    let mut index = 0;
    while let Some(letter) = letters.get(index) {
        signs.push(*letter);
        index += 1;
        if let (true, Some('x' | 'X'), Some(next)) = (
            letter.is_ascii_digit(),
            letters.get(index),
            letters
                .get(index + 1)
                .filter(|next| next.is_ascii_alphanumeric()),
        ) {
            // The next letter belongs to this match, so a match cannot start
            // with it.
            signs.push('×');
            signs.push(*next);
            index += 2;
        }
    }
    signs
}

/// The quality, when the text is not a way to fit.
fn quality(text: &str) -> Option<u8> {
    let value = Value::from(text);
    // PHP compares a text that is not a number as a text.
    let is_quality = if is_numeric(text.as_bytes()) {
        (0.0..=100.0).contains(&ops::to_float(&value))
    } else {
        ("0"..="100").contains(&text)
    };
    (value.is_truthy() && is_quality)
        .then(|| u8::try_from(ops::to_int(&value)).ok())
        .flatten()
}

fn parse_fit(fit: &str) -> &str {
    match fit {
        "n" | "contain" | "default" => "contain",
        "m" | "max" => "max",
        "f" | "fill" => "fill",
        "s" | "stretch" => "stretch",
        "c" | "crop" => "crop",
        other => other,
    }
}

/// `SymfonyResponseFactory::create()` for a copy that a browser can keep.
fn file(contents: Vec<u8>, media_type: &str, is_kept: bool) -> Page {
    let length = contents.len().to_string();
    let headers = ResponseHeaderBag::new([("Content-Type", media_type)]).map_err(foundation)?;
    let mut response = Response::new(Some(contents), 200, headers).map_err(foundation)?;
    if is_kept {
        let now = DateTimeImmutable::now(TimeZone::Utc);
        let until = now.timestamp() + MAX_AGE;
        let until = DateTimeImmutable::from_timestamp(until, 0, TimeZone::Utc);
        keep(&mut response, &length, &until).map_err(foundation)?;
    }
    Ok(ResponseHandle::new(response))
}

fn keep(
    response: &mut Response,
    length: &str,
    until: &DateTimeImmutable,
) -> symfony_http_foundation::exception::Result<()> {
    let headers = response.headers_mut();
    headers.set(b"Content-Length", length, true)?;
    response.set_public()?;
    response.set_max_age(MAX_AGE)?;
    response.set_expires(Some(until))?;
    Ok(())
}

/// `sendErrorImage()`: the picture that says that there is no image. It is in
/// the assets of Bolt, in the public folder of the site.
fn error_image(config: &Config) -> Page {
    let image = folder(config, "web")
        .and_then(|folder| std::fs::read(format!("{folder}/assets/images/404-image.png")).ok());
    let Some(image) = image else {
        return Err(super::not_found("The image does not exist"));
    };
    file(image, "image/png", false)
}
