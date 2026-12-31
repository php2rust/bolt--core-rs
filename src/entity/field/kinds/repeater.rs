//! `CollectionField` and `SetField`: fields that have other fields in them,
//! with `FieldParentTrait`.

use php2rs_compatibility_tools::php_array;
use php2rs_compatibility_tools::value::{PhpArray, Value};

use super::class;
use crate::entity::content::Content;
use crate::entity::field::Field;
use crate::entity::field::kind::{FieldKind, Role};
use crate::entity::{Entity, Outcome, on_class};
use crate::support::arr;
use crate::support::collection::{self, unwrap};

const ROLES: &[Role] = &[
    Role::Excerptable,
    Role::Parent,
    Role::List,
    Role::RawPersistable,
    Role::Iterator,
];

fn children(field: &Field) -> Outcome<PhpArray> {
    field.read("fields").map(|fields| arr::cast(&fields))
}

/// The fields of `value`, with `field` as their parent.
fn adopt(field: &Field, value: &Value) -> Outcome<Vec<Field>> {
    let children: Vec<Field> = arr::cast(&unwrap(value))
        .values()
        .filter_map(Field::of_value)
        .collect();
    for child in &children {
        child.set_parent(Some(field))?;
    }
    Ok(children)
}

/// The definitions of the fields in a definition.
fn definitions(definition: &PhpArray) -> PhpArray {
    arr::isset(definition, "fields").map_or_default(arr::cast)
}

/// `shouldThisBeTranslatable()`: a field in it has more than one locale.
fn is_localized(definition: &PhpArray) -> bool {
    definitions(definition)
        .values()
        .any(|child| is_localized(&arr::cast(child)))
        || !arr::is_empty(definition, "localize")
}

/// `__toString()`: the texts of the fields that can be in an excerpt.
fn text(field: &Field) -> Outcome<String> {
    let mut texts = Vec::new();
    for child in children(field)?.values().filter_map(Field::of_value) {
        if child.is(Role::Excerptable) {
            texts.push(child.text()?);
        }
    }
    Ok(texts.join(" "))
}

/// `FieldParentTrait::setLocale()`.
fn set_locale(field: &Field, locale: Option<&str>) -> Outcome<()> {
    for child in children(field)?.values().filter_map(Field::of_value) {
        child.set_locale(locale)?;
    }
    Ok(())
}

/// `CollectionField`: a list of fields.
pub struct Collection;

impl FieldKind for Collection {
    fn class(&self) -> &'static str {
        class!("CollectionField")
    }

    fn name(&self) -> &'static str {
        "collection"
    }

    fn roles(&self) -> &'static [Role] {
        ROLES
    }

    fn value(&self, field: &Field) -> Outcome<PhpArray> {
        children(field)
    }

    fn set_value(&self, field: &Field, value: Value) -> Outcome<()> {
        adopt(field, &value)?;
        field.write("fields", arr::cast(&unwrap(&value)))
    }

    fn api_value(&self, field: &Field) -> Outcome<Value> {
        let mut result = Vec::new();
        for child in children(field)?.values().filter_map(Field::of_value) {
            let entry = php_array![
                "name" => child.name()?,
                "type" => child.kind().name(),
                "value" => child.api_value()?,
            ];
            result.push(entry.into());
        }
        Ok(PhpArray::list(result).into())
    }

    fn default_value(&self, field: &Field) -> Outcome<Value> {
        let definitions = definitions(&field.definition()?);
        let mut result = Vec::new();
        for entry in arr::cast(&unwrap(&field.defined_default()?)).values() {
            let entry = arr::cast(&unwrap(entry));
            let name = arr::text_of(&entry, "field");
            let definition = arr::isset(&definitions, &name).map_or_default(arr::cast);
            let child = Field::from_definition(&definition, &name, "")?;
            child.set_value(entry.get_bytes(b"default").cloned().unwrap_or_default())?;
            result.push(child.value());
        }
        Ok(PhpArray::list(result).into())
    }

    fn text(&self, field: &Field) -> Outcome<String> {
        text(field)
    }

    fn is_translatable(&self, field: &Field) -> Outcome<bool> {
        Ok(is_localized(&field.definition()?))
    }

    fn set_locale(&self, field: &Field, locale: Option<&str>) -> Outcome<()> {
        set_locale(field, locale)
    }

    fn register_methods(&self) {
        on_class::<Field>(self.class(), "getTemplates", |field, _| {
            let mut templates = PhpArray::new();
            for (key, definition) in &definitions(&field.definition()?) {
                let name = arr::key_text(key);
                let definition = arr::cast(definition);
                let template = Field::from_definition(&definition, "", &name)?;
                template.set_definition(&name, definition)?;
                template.set_name(&name)?;
                templates.insert(key.clone(), template.value());
            }
            Ok(templates.into())
        });
    }
}

/// `SetField`: a group of fields, each with its own name.
pub struct Set;

impl Set {
    /// `getFieldsFromDefinition()`.
    fn defined(field: &Field) -> Outcome<PhpArray> {
        let mut fields = PhpArray::new();
        for (key, definition) in &definitions(&field.definition()?) {
            let name = arr::key_text(key);
            let child = Field::from_definition(&arr::cast(definition), &name, "")?;
            fields.insert(key.clone(), child.value());
        }
        Ok(fields)
    }
}

impl FieldKind for Set {
    fn class(&self) -> &'static str {
        class!("SetField")
    }

    fn name(&self) -> &'static str {
        "set"
    }

    fn roles(&self) -> &'static [Role] {
        ROLES
    }

    fn value(&self, field: &Field) -> Outcome<PhpArray> {
        children(field)
    }

    /// Sorts the fields in the order of the definition; the others come after
    /// them.
    fn set_value(&self, field: &Field, value: Value) -> Outcome<()> {
        if !matches!(collection::unwrap(&value), Value::Array(_)) {
            return Ok(());
        }
        let mut given = PhpArray::new();
        for child in adopt(field, &value)? {
            given.insert(child.name()?.as_str(), child.value());
        }
        let mut sorted = PhpArray::new();
        for key in definitions(&field.definition()?).keys() {
            if let Some(child) = given.get(key) {
                sorted.insert(key.clone(), child.clone());
            }
        }
        field.write("fields", PhpArray::merge(&[&sorted, &given]))
    }

    fn set_content(&self, field: &Field, content: Option<&Content>) -> Outcome<()> {
        for child in children(field)?.values().filter_map(Field::of_value) {
            match content {
                Some(content) => content.add_field(&child)?,
                None => child.set_content(None)?,
            }
        }
        field.set_own_content(content)
    }

    fn api_value(&self, field: &Field) -> Outcome<Value> {
        let mut result = PhpArray::new();
        for (key, child) in &children(field)? {
            if let Some(child) = Field::of_value(child) {
                result.insert(key.clone(), child.api_value()?);
            }
        }
        Ok(result.into())
    }

    fn default_value(&self, field: &Field) -> Outcome<Value> {
        let fields = Self::defined(field)?;
        for (name, default) in &arr::cast(&unwrap(&field.defined_default()?)) {
            if let Some(child) = fields.get(name).and_then(Field::of_value) {
                child.set_value(unwrap(default))?;
            }
        }
        Ok(fields.into())
    }

    fn text(&self, field: &Field) -> Outcome<String> {
        text(field)
    }

    fn is_translatable(&self, field: &Field) -> Outcome<bool> {
        Ok(is_localized(&field.definition()?))
    }

    fn set_locale(&self, field: &Field, locale: Option<&str>) -> Outcome<()> {
        set_locale(field, locale)
    }

    fn register_methods(&self) {
        on_class::<Field>(self.class(), "getValueForEditor", |field, _| {
            field.values_for_editor().map(Value::Array)
        });
    }

    fn values_for_editor(&self, field: &Field) -> Outcome<PhpArray> {
        let defined = Self::defined(field)?;
        let mut held = PhpArray::new();
        for (key, child) in &children(field)? {
            if defined.contains_key(key) {
                held.insert(key.clone(), child.clone());
            }
        }
        let defaults = arr::cast(&field.default_value()?);
        Ok(PhpArray::merge(&[&defined, &defaults, &held]))
    }
}
