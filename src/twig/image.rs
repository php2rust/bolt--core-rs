//! Port of `src/Twig/ImageExtension.php`.

use std::fs;
use std::path::Path;

use php2rs_compatibility_tools::value::html::{Quotes, htmlentities_once};
use php2rs_compatibility_tools::value::{PhpString, Value, ops};
use twig::runtime::{Call, R};

use crate::entity::field::kind::Role;
use crate::entity::{Content, Entity, Field, Outcome};
use crate::repository::media::{by_filename, by_id};
use crate::support::arr;
use crate::thumbnail::Thumbnail;
use crate::twig::{Arguments, or_null, warn};
use crate::{presentation, site};

/// The image of a record; any other value as it is.
fn image_of(value: &Value) -> Outcome<Value> {
    match Content::of_value(value) {
        Some(content) => {
            let image = presentation::image(&content)?;
            Ok(or_null(image.map(|image| image.value())))
        }
        None => Ok(value.clone()),
    }
}

fn image_field(value: &Value) -> Option<Field> {
    Field::of_value(value).filter(|field| field.is(Role::MediaAware))
}

/// `getFilename($image, true)`: the path below the folder of the files.
fn filename(value: &Value) -> Outcome<String> {
    let image = image_of(value)?;
    if let Some(field) = image_field(&image) {
        return field.get("filename").map(|name| arr::text(&name));
    }
    Ok(match &image {
        Value::Array(image) => arr::text_of(image, "filename"),
        image => ops::to_string(image)?.to_string_lossy().into_owned(),
    })
}

/// `getAlt()`.
fn alternative(value: &Value) -> Outcome<String> {
    let image = image_of(value)?;
    let text = if let Some(field) = image_field(&image) {
        arr::text(&field.get("alt")?)
    } else {
        match &image {
            Value::Array(image) => arr::text_of(image, "alt"),
            Value::String(name) => name.to_string_lossy().into_owned(),
            _ => String::new(),
        }
    };
    // `htmlentities()` changes each `&`, also one of a reference.
    let text = htmlentities_once(text.replace('&', "&amp;").as_bytes(), Quotes::Both);
    Ok(String::from_utf8_lossy(&text).into_owned())
}

fn thumbnail_path(value: &Value, folder: Option<&str>, size: &Thumbnail) -> Outcome<String> {
    let mut name = filename(value)?;
    if let Some(folder) = folder.filter(|folder| !folder.is_empty())
        && !name.is_empty()
    {
        name = format!("{folder}/{name}");
    }
    Ok(size.path(&name, Some(site::current()?.config())))
}

/// `popup()`: a small image with a link to the large one.
pub fn popup(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let arguments = Arguments(arguments);
    let image = arguments.value(0);
    let link = match image_of(image)? {
        Value::Array(image) => arr::text_of(&image, "filename"),
        image => ops::to_string(&image)?.to_string_lossy().into_owned(),
    };
    let size = Thumbnail {
        width: arguments.int(1),
        height: arguments.int(2),
        ..Thumbnail::default()
    };
    // PHP writes the name of the variable, not the class.
    let class = if arguments.is_on(3) {
        " class=\"{$class}\""
    } else {
        ""
    };
    Ok(format!(
        "<a href=\"{link}\" class=\"bolt-popup\"><img src=\"{}\" alt=\"{}\"{class}></a>",
        thumbnail_path(image, None, &size)?,
        alternative(image)?,
    )
    .into())
}

/// `showImage()`.
pub fn show(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let arguments = Arguments(arguments);
    let image = arguments.value(0);
    let size = |index: usize, name: &str| match arguments.int(index) {
        0 if arguments.value(index).is_null() => String::new(),
        0 => "0".to_owned(),
        size => format!("{name}=\"{size}\""),
    };
    let lazy = if arguments.is_on(3) {
        "loading=\"lazy\""
    } else {
        ""
    };
    Ok(format!(
        "<img src=\"{}\" alt=\"{}\" {} {} {lazy}>",
        file_url(&filename(image)?),
        alternative(image)?,
        size(1, "width"),
        size(2, "height"),
    )
    .into())
}

/// The address of a file in the package `files`.
fn file_url(name: &str) -> String {
    if name.contains("://") || name.starts_with('/') {
        name.to_owned()
    } else {
        format!("/files/{name}")
    }
}

/// `thumbnail()`.
pub fn thumbnail(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let arguments = Arguments(arguments);
    let size = Thumbnail {
        width: arguments.int(1),
        height: arguments.int(2),
        location: arguments.optional_text(3)?,
        fit: arguments.optional_text(5)?,
        quality: arguments.int(6),
    };
    let folder = arguments.optional_text(4)?;
    Ok(thumbnail_path(arguments.value(0), folder.as_deref(), &size)?.into())
}

/// `getMedia()`: the entry of the media library for an image.
pub fn media(call: &Call<'_>, arguments: Vec<Value>) -> R {
    let arguments = Arguments(arguments);
    let services = site::current()?.services()?;
    let manager = services.manager();
    let media = if let Some(field) = image_field(arguments.value(0)) {
        let id = field.get("media")?;
        let name = field.get("filename")?;
        if id.is_truthy() {
            by_id(manager, ops::to_int(&id))?
        } else if name.is_truthy() {
            by_filename(manager, &arr::text(&name), "files")?
        } else {
            None
        }
    } else if let Value::Array(image) = arguments.value(0)
        && let Some(id) = image.get_bytes(b"media")
    {
        by_id(manager, ops::to_int(id))?
    } else {
        return warn(
            call,
            "Incorrect usage of `media`-filter",
            "The `media`-filter can only be applied to an `ImageField`, or an array that has a \
             key named `media` which holds an id.",
        );
    };
    Ok(or_null(media.map(|media| media.value())))
}

/// `getSvg()`: the code of an SVG image, `null` for another image and for one
/// that does not exist.
pub fn svg(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let url = file_url(&filename(Arguments(arguments).value(0))?);
    if Path::new(&url).extension().is_none_or(|end| end != "svg") {
        return Ok(Value::Null);
    }
    let services = site::current()?.services()?;
    let file = services.public_folder().join(url.trim_start_matches('/'));
    let code = fs::read(file).ok();
    Ok(or_null(code.map(PhpString::from).map(Value::String)))
}
