//! The types of fields with files and images.

use php2rs_compatibility_tools::value::{Key, PhpArray, Value, ops};

use super::class;
use crate::entity::field::kind::{FieldKind, Role, of_class};
use crate::entity::field::{Field, string_of};
use crate::entity::{Entity, Outcome, on_class};
use crate::site;
use crate::support::collection::unwrap;
use crate::support::{arr, json, str};
use crate::thumbnail::Thumbnail;

/// `FileField` and `ImageField`.
pub struct File {
    class: &'static str,
    name: &'static str,
    roles: &'static [Role],
    /// The entries of the value, in their order.
    entries: &'static [&'static str],
}

/// `FileField`.
pub const FILE: File = File {
    class: class!("FileField"),
    name: "file",
    roles: &[Role::Countable, Role::RawPersistable],
    entries: &["filename", "path", "fieldname", "url", "extension"],
};

/// `ImageField`.
pub const IMAGE: File = File {
    class: class!("ImageField"),
    name: "image",
    roles: &[Role::MediaAware, Role::Countable, Role::RawPersistable],
    entries: &[
        "filename",
        "path",
        "media",
        "thumbnail",
        "fieldname",
        "alt",
        "extra",
        "url",
        "extension",
    ],
};

impl File {
    fn is_image(&self) -> bool {
        self.roles.contains(&Role::MediaAware)
    }

    /// `getFieldBase()`.
    fn empty_value(&self) -> PhpArray {
        let mut value = PhpArray::new();
        for entry in self.entries {
            let empty = match *entry {
                "extra" => PhpArray::new().into(),
                _ => "".into(),
            };
            value.insert(*entry, empty);
        }
        value
    }
}

/// `getPath()`: the path of the file for a browser.
fn path(filename: &str) -> String {
    if filename.is_empty() {
        return String::new();
    }
    package_url("/files/", filename)
}

/// `(new PathPackage($base, new EmptyVersionStrategy()))->getUrl($path)`.
fn package_url(base: &str, path: &str) -> String {
    if path.starts_with('/') || path.contains("://") || path.starts_with("//") {
        path.to_owned()
    } else {
        format!("{base}{path}")
    }
}

/// `pathinfo($path, PATHINFO_EXTENSION)`.
fn extension(path: &str) -> &str {
    let name = path.rsplit('/').next().unwrap_or_default();
    name.rsplit_once('.').map_or("", |(_, extension)| extension)
}

/// The path of the thumbnail that the definition asks for.
fn thumbnail(filename: &str, definition: &PhpArray) -> String {
    let settings = arr::isset(definition, "thumbnails").map(arr::cast);
    let dimensions = settings
        .as_ref()
        .and_then(|settings| arr::isset(settings, "size"))
        .map(arr::cast);
    let side = |index: i64| match &dimensions {
        Some(size) => size.get(&index.into()).map_or(0, ops::to_int),
        None => 400,
    };
    let fit = settings.map(|settings| arr::text_of(&settings, "cropping"));
    Thumbnail {
        width: side(0),
        height: side(1),
        fit: fit.filter(|fit| !fit.is_empty()),
        ..Thumbnail::default()
    }
    .path(filename, None)
}

impl FieldKind for File {
    fn class(&self) -> &'static str {
        self.class
    }

    fn name(&self) -> &'static str {
        self.name
    }

    fn roles(&self) -> &'static [Role] {
        self.roles
    }

    /// Gives each extra entry of an image a label.
    fn complete_definition(&self, definition: &mut PhpArray) {
        let Some(Value::Array(extra)) = arr::isset(definition, "extra") else {
            return;
        };
        if !self.is_image() || extra.is_empty() {
            return;
        }
        let mut extra = extra.clone();
        for (key, entry) in &extra.clone() {
            let mut entry = arr::cast(entry);
            if entry.get_bytes(b"label").is_none() {
                entry.insert("label", str::ucwords(&arr::key_text(key)).into());
                extra.insert(key.clone(), entry.into());
            }
        }
        definition.insert("extra", extra.into());
    }

    fn value(&self, field: &Field) -> Outcome<PhpArray> {
        let mut value = PhpArray::merge(&[&self.empty_value(), &field.stored_value()?]);
        value.remove(&Key::from(0));
        value.insert("fieldname", field.name()?.into());
        if arr::is_empty(&value, "filename") {
            return Ok(value);
        }
        let filename = string_of(&field.get("filename")?);
        let path = path(&filename);
        value.insert("extension", extension(&path).into());
        value.insert(
            "url",
            format!("{}{path}", site::current()?.host_url()).into(),
        );
        value.insert("path", path.into());
        if self.is_image() {
            let thumbnail = thumbnail(&filename, &field.definition()?);
            value.insert("thumbnail", package_url("/thumbs/", &thumbnail).into());
        }
        Ok(value)
    }

    fn text(&self, field: &Field) -> Outcome<String> {
        Ok(path(&string_of(&field.get("filename")?)))
    }

    fn register_methods(&self) {
        if !self.is_image() {
            return;
        }
        on_class::<Field>(self.class, "includeAlt", |field, _| {
            let definition = field.definition()?;
            let alt = definition.get_bytes(b"alt");
            Ok(Value::Bool(matches!(alt, None | Some(Value::Bool(true)))))
        });
    }
}

/// `FilelistField` and `ImagelistField`.
pub struct FileList {
    class: &'static str,
    name: &'static str,
    /// The class of the items.
    item: &'static str,
}

/// `FilelistField`.
pub const FILE_LIST: FileList = FileList {
    class: class!("FilelistField"),
    name: "filelist",
    item: FILE.class,
};

/// `ImagelistField`.
pub const IMAGE_LIST: FileList = FileList {
    class: class!("ImagelistField"),
    name: "imagelist",
    item: IMAGE.class,
};

impl FileList {
    /// A field for each item.
    fn items(&self, values: &PhpArray) -> Outcome<PhpArray> {
        let mut items = PhpArray::new();
        for (index, (key, value)) in values.iter().enumerate() {
            let item = Field::new(&*of_class(self.item))?;
            item.set_name(&arr::key_text(key))?;
            item.set_value(unwrap(value))?;
            items.insert(i64::try_from(index).unwrap_or(i64::MAX), item.value());
        }
        Ok(items)
    }

    fn api_values(field: &Field) -> Outcome<Value> {
        let mut result = Vec::new();
        for item in field.values()?.values().filter_map(Field::of_value) {
            result.push(item.api_value()?);
        }
        Ok(PhpArray::list(result).into())
    }
}

/// `getRawValue()`.
fn raw_value(field: &Field) -> Outcome<PhpArray> {
    let values = field.stored_value()?;
    let has_items = values.first().is_some_and(|(_, value)| value.is_truthy());
    Ok(if has_items { values } else { PhpArray::new() })
}

impl FieldKind for FileList {
    fn class(&self) -> &'static str {
        self.class
    }

    fn name(&self) -> &'static str {
        self.name
    }

    fn roles(&self) -> &'static [Role] {
        &[Role::List, Role::RawPersistable, Role::Iterator]
    }

    fn value(&self, field: &Field) -> Outcome<PhpArray> {
        self.items(&raw_value(field)?)
    }

    fn api_value(&self, field: &Field) -> Outcome<Value> {
        if !field.is_translatable()? {
            return Self::api_values(field);
        }
        let mut result = PhpArray::new();
        for translation in field.translations()? {
            let locale = translation.locale()?;
            field.set_current_locale(&locale)?;
            result.insert(locale.as_str(), Self::api_values(field)?);
        }
        Ok(result.into())
    }

    fn default_value(&self, field: &Field) -> Outcome<Value> {
        let default = arr::cast(&unwrap(&field.defined_default()?));
        self.items(&default).map(Value::Array)
    }

    fn register_methods(&self) {
        on_class::<Field>(self.class, "getRawValue", |field, _| {
            raw_value(field).map(Value::Array)
        });
        on_class::<Field>(self.class, "getJsonValue", |field, _| {
            let fields = if field.is_new()? {
                arr::cast(&field.default_value()?)
            } else {
                field.values()?
            };
            let mut values = Vec::new();
            for item in fields.values().filter_map(Field::of_value) {
                values.push(item.values()?.into());
            }
            Ok(json::encoded(&PhpArray::list(values).into()))
        });
    }
}
