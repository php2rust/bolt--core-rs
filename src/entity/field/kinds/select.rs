//! `SelectField`.

use php2rs_compatibility_tools::value::{Key, PhpArray, Value};

use super::class;
use crate::entity::field::Field;
use crate::entity::field::kind::{FieldKind, Role};
use crate::entity::{Outcome, on_class};
use crate::support::collection::{COLLECTION, Collection, unwrap};
use crate::support::{arr, json};

/// `SelectField`: one or more of the options in the definition, or records of
/// a content type.
pub struct Select;

/// `array_filter((array) $value)`.
fn filled(value: &Value) -> PhpArray {
    let mut filled = PhpArray::new();
    for (key, value) in &arr::cast(&unwrap(value)) {
        if value.is_truthy() {
            filled.insert(key.clone(), value.clone());
        }
    }
    filled
}

/// The content type in a setting such as `pages/title`.
fn content_type(options: &Value) -> Option<String> {
    let Value::String(options) = options else {
        return None;
    };
    let options = options.to_string_lossy();
    options.split_once('/').map(|(name, _)| name.to_owned())
}

/// `getOptions()`. A setting that names a PHP service or function is a plain
/// text here.
pub fn options(field: &Field) -> Outcome<Value> {
    field.setting("values")
}

/// `getContentType()`: the content type whose records the user can choose.
pub fn selected_type(field: &Field) -> Outcome<Option<String>> {
    field
        .setting("values")
        .map(|options| content_type(&options))
}

/// `isContentSelect()`.
pub fn is_content_select(field: &Field) -> Outcome<bool> {
    selected_type(field).map(|name| name.is_some())
}

impl FieldKind for Select {
    fn class(&self) -> &'static str {
        class!("SelectField")
    }

    fn name(&self) -> &'static str {
        "select"
    }

    fn roles(&self) -> &'static [Role] {
        &[Role::RawPersistable, Role::Iterator]
    }

    fn set_value(&self, field: &Field, value: Value) -> Outcome<()> {
        let value = match &value {
            Value::String(text) => json::decode_any(text.as_bytes())
                .filter(|value| !value.is_null())
                .unwrap_or(value),
            _ => value,
        };
        let values = filled(&value).values().cloned().collect::<Vec<_>>();
        field.store(&PhpArray::list(values).into())
    }

    fn value(&self, field: &Field) -> Outcome<PhpArray> {
        let value = field.stored_value()?;
        if !value.is_empty() || field.allows_empty()? {
            return Ok(filled(&value.into()));
        }
        // The first option, or the setting itself for records.
        Ok(match field.setting("values")? {
            Value::Array(options) => options
                .keys()
                .next()
                .map_or_default(|key| filled(&key.to_value())),
            other => filled(&other),
        })
    }

    fn parsed_value(&self, field: &Field) -> Outcome<Value> {
        let value = field.plain_parsed_value()?;
        let is_multiple = field.setting("multiple")?.is_truthy();
        Ok(match value {
            Value::Array(_) => value,
            other if is_multiple => PhpArray::list([other]).into(),
            other => other,
        })
    }

    fn default_value(&self, field: &Field) -> Outcome<Value> {
        Ok(PhpArray::list([field.defined_default()?]).into())
    }

    fn register_methods(&self) {
        let class = self.class();
        on_class::<Field>(class, "isContentSelect", |field, _| {
            is_content_select(field).map(Value::Bool)
        });
        on_class::<Field>(class, "getOptions", |field, _| {
            options(field).map(crate::support::collection::wrap)
        });
        on_class::<Field>(class, "getContentType", |field, _| {
            let name = content_type(&options(field)?);
            Ok(name.map_or(Value::Bool(false), Value::from))
        });
        on_class::<Field>(class, "getSelectedIds", |field, _| {
            Ok(arr::implode(" || ", &field.stored_value()?).into())
        });
        on_class::<Field>(class, "getSelected", |field, _| {
            let selected = field.stored_value()?;
            if is_content_select(field)? {
                return Ok(Collection::value(COLLECTION, selected));
            }
            let chosen: Vec<Key> = selected.values().filter_map(Key::from_value).collect();
            let mut found = PhpArray::new();
            for (key, value) in &arr::cast(&unwrap(&options(field)?)) {
                if chosen.contains(key) {
                    found.insert(key.clone(), value.clone());
                }
            }
            Ok(Collection::value(COLLECTION, found))
        });
    }
}
