//! Port of the field methods of `src/Configuration/Parser/ContentTypesParser.php`
//! and of `src/Configuration/Content/FieldType.php`.

use php2rs_compatibility_tools::php_array;
use php2rs_compatibility_tools::value::{Key, PhpArray, Value};

use crate::configuration::parser::defaults;
use crate::error::ConfigurationError;
use crate::support::{arr, str};

/// The extensions that an image field takes when the site accepts them.
const IMAGE_EXTENSIONS: [&str; 7] = ["gif", "jpg", "jpeg", "png", "svg", "avif", "webp"];

/// The field types that contain other fields.
const REPEATERS: [&str; 2] = ["collection", "set"];

/// The field types that cannot be in another field.
const NOT_IN_REPEATERS: [&str; 4] = ["repeater", "slug", "templatefield", "templateselect"];

/// `FieldType::defaults()`.
pub fn field_defaults() -> Result<PhpArray, ConfigurationError> {
    defaults(include_str!("field.yaml"))
}

/// Reads the fields of the content types of one site.
#[derive(Debug)]
pub struct FieldParser<'a> {
    /// The settings of `config.yaml`.
    pub general: &'a PhpArray,
    /// The locale of a field that does not name one.
    pub default_locale: &'a str,
    /// What [`field_defaults`] gives.
    pub defaults: PhpArray,
}

impl FieldParser<'_> {
    /// `parseFieldsAndGroups()`: the fields and the names of their groups.
    pub fn parse_all(
        &self,
        mut fields: PhpArray,
    ) -> Result<(PhpArray, PhpArray), ConfigurationError> {
        let mut group = Value::from("content");
        let mut groups = PhpArray::new();
        // There is always a slug, but it is not in the editor when the file
        // does not have it.
        if arr::isset(&fields, "slug").is_none() {
            fields.insert(
                "slug",
                php_array!["type" => "slug", "hidden" => true].into(),
            );
        }
        for (key, field) in &fields.clone() {
            let mut field = arr::cast(field);
            self.parse(key, &mut field, &mut group)?;
            let is_repeater = arr::isset(&field, "fields").is_some();
            let mut field = self.with_defaults(&field, key);
            groups.insert(Key::from(arr::text(&group)), group.clone());
            if is_repeater && !self.parse_repeater(&mut field, &group)? {
                fields.remove(key);
            } else {
                fields.insert(key.clone(), field.into());
            }
        }
        self.complete_slug(&mut fields);
        Ok((fields, groups))
    }

    /// Makes sure that the slug has a list of the fields that it uses.
    fn complete_slug(&self, fields: &mut PhpArray) {
        let first = fields.keys().next().map_or_default(Key::to_value);
        let mut slug = match arr::isset(fields, "slug") {
            Some(Value::Array(slug)) => slug.clone(),
            _ => self.defaults.clone(),
        };
        let uses = arr::isset(&slug, "uses").map_or_else(|| arr::cast(&first), arr::cast);
        slug.insert("uses", uses.into());
        slug.insert("type", "slug".into());
        fields.insert("slug", slug.into());
    }

    /// `new FieldType($field, $key)`.
    fn with_defaults(&self, field: &PhpArray, key: &Key) -> PhpArray {
        let mut field = field.clone();
        let slug = key.to_value();
        if slug.is_truthy() {
            field.insert("slug", slug);
        }
        PhpArray::merge(&[&self.defaults, &field])
    }

    /// `parseField()`: the settings that the file leaves out.
    fn parse(
        &self,
        key: &Key,
        field: &mut PhpArray,
        group: &mut Value,
    ) -> Result<(), ConfigurationError> {
        let name = str::make_safe_strict(&arr::key_text(key), "").replace('-', "_");
        if arr::is_empty(field, "type") {
            return Err(ConfigurationError::invalid(format!(
                "Field \"{name}\" has no \"type\" set."
            )));
        }
        let field_type = arr::text_of(field, "type");
        self.parse_extensions(&field_type, field);
        if field_type == "select" {
            parse_select(field);
        }
        if arr::is_empty(field, "label") {
            field.insert("label", str::humanize(&name).into());
        }
        let is_text = matches!(
            field_type.as_str(),
            "text" | "textarea" | "html" | "markdown"
        );
        arr::set_default(field, "allow_html", is_text);
        arr::set_default(field, "sanitise", is_text);
        arr::set_default(field, "localize", false);
        if arr::is_empty(field, "group") {
            field.insert("group", group.clone());
        } else {
            *group = arr::isset(field, "group").cloned().unwrap_or_default();
        }
        arr::set_default(field, "default_locale", self.default_locale);
        // The same patterns as those of the form validation of HTML 5.
        match arr::text_of(field, "pattern").as_str() {
            "email" => field.insert(
                "pattern",
                r"[A-Za-z0-9!#$%&'*+/=?^_`{|}~.-]+@[A-Za-z0-9-]+(\.[A-Za-z0-9-]+)+".into(),
            ),
            "url" => field.insert(
                "pattern",
                r"^(https?://)?([a-zA-Z0-9]([a-zA-ZäöüÄÖÜ0-9\-]{0,61}[a-zA-Z0-9])?\.)+[a-zA-Z]{2,6}?((.*))?$".into(),
            ),
            _ => {}
        }
        Ok(())
    }

    /// The extensions and the folder for the files of a field.
    fn parse_extensions(&self, field_type: &str, field: &mut PhpArray) {
        let accepted = arr::isset(self.general, "accept_file_types");
        let default = match field_type {
            "file" | "filelist" => accepted.cloned().unwrap_or_default(),
            "image" | "imagelist" => {
                let accepted = accepted.map_or_default(arr::cast);
                let accepted: Vec<_> = accepted.values().map(arr::text).collect();
                let extensions = IMAGE_EXTENSIONS
                    .into_iter()
                    .filter(|extension| accepted.iter().any(|held| held == extension));
                PhpArray::list(extensions.map(Value::from)).into()
            }
            _ => return,
        };
        let extensions = if arr::is_empty(field, "extensions") {
            default
        } else {
            arr::isset(field, "extensions").cloned().unwrap_or_default()
        };
        let extensions = PhpArray::list(arr::cast(&extensions).values().cloned());
        field.insert("extensions", extensions.into());
        if arr::is_empty(field, "upload") {
            let location = arr::isset(self.general, "upload_location");
            field.insert("upload", location.cloned().unwrap_or_default());
        }
    }

    /// `parseFieldRepeaters()`: the fields of a set or a collection. `false`
    /// when the field cannot contain others.
    fn parse_repeater(
        &self,
        repeater: &mut PhpArray,
        group: &Value,
    ) -> Result<bool, ConfigurationError> {
        let Some(Value::Array(fields)) = arr::isset(repeater, "fields") else {
            return Ok(false);
        };
        if !REPEATERS.contains(&arr::text_of(repeater, "type").as_str()) {
            return Ok(false);
        }
        let mut group = group.clone();
        let mut parsed = PhpArray::new();
        for (key, field) in fields {
            let mut field = arr::cast(field);
            if arr::isset(&field, "fields").is_some() {
                field = self.with_defaults(&field, key);
                self.parse_repeater(&mut field, &group)?;
            }
            self.parse(key, &mut field, &mut group)?;
            if !NOT_IN_REPEATERS.contains(&arr::text_of(&field, "type").as_str()) {
                parsed.insert(key.clone(), field.into());
            }
        }
        repeater.insert("fields", parsed.into());
        Ok(true)
    }
}

/// `['yes', 'no']` becomes `{'yes': 'yes', 'no': 'no'}`.
fn parse_select(field: &mut PhpArray) {
    if let Some(Value::Array(values)) = arr::isset(field, "values")
        && !arr::is_associative(values)
    {
        let values: PhpArray = values
            .values()
            .map(|value| (Key::from(arr::text(value)), value.clone()))
            .collect();
        field.insert("values", values.into());
    }
    arr::set_default(field, "multiple", false);
}
