//! Port of `src/Entity/Field.php`, of the traits that it uses, and of
//! `FieldRepository::factory()`.

use std::sync::{Arc, LazyLock};

use php2rs_compatibility_tools::value::{PhpArray, Value};
use php2rs_doctrine_orm::collection_object::{self, ArrayCollectionObject};
use php2rs_doctrine_orm::mapping::attributes::{
    DiscriminatorColumn, DiscriminatorMap, InheritanceType, JoinColumn, JoinColumnProperties,
    ManyToOne, OneToMany,
};
use php2rs_doctrine_orm::object::construct;
use php2rs_doctrine_orm::run_now::run_now;
use regex::Regex;
use twig::markup::Markup;

pub mod definition;
pub mod kind;
pub(crate) mod kinds;

use crate::entity::content::Content;
use crate::entity::declaration::{EntityClass, Type, cascade, column, nullable, text};
use crate::entity::field::kind::{FieldKind, Role};
use crate::entity::field_translation::FieldTranslation;
use crate::entity::{Entity, Outcome, entity, on, on_class};
use crate::error::FieldError;
use crate::site;
use crate::support::arr;
use crate::support::collection::{Collection, FIELD_TYPE, unwrap};

entity! {
    /// A field of a record.
    Field, "Bolt\\Entity\\Field"
}

/// `FieldInterface`.
const FIELD_INTERFACE: &str = "Bolt\\Entity\\FieldInterface";

impl Field {
    /// `FieldRepository::factory()`: a new field with this definition.
    pub fn from_definition(definition: &PhpArray, name: &str, label: &str) -> Outcome<Self> {
        let type_name = arr::text_of(definition, "type");
        let field = Self::new(&*kind::of_name(&type_name))?;
        if !name.is_empty() {
            field.set_name(name)?;
        }
        let name = if name.is_empty() { &type_name } else { name };
        field.set_definition(name, definition.clone())?;
        if !label.is_empty() {
            field.set_label(label)?;
        }
        if definition.get_bytes(b"default_locale").is_some() {
            let locale = arr::text_of(definition, "default_locale");
            field.set_default_locale(&locale)?;
            field.set_locale(Some(&locale))?;
        }
        Ok(field)
    }

    /// A new field of a type.
    pub fn new(kind: &dyn FieldKind) -> Outcome<Self> {
        construct(kind.class(), &[]).map(Self::from_object)
    }

    /// The type of the field.
    pub fn kind(&self) -> Arc<dyn FieldKind> {
        kind::of_class(self.object().class())
    }

    /// Whether the type has an interface.
    pub fn is(&self, role: Role) -> bool {
        self.kind().roles().contains(&role)
    }

    /// `getId()`: `0` for a new field.
    pub fn id(&self) -> Outcome<Value> {
        self.read("id")
    }

    /// `isNew()`.
    pub fn is_new(&self) -> Outcome<bool> {
        Ok(matches!(self.id()?, Value::Int(0)))
    }

    /// `getName()`.
    pub fn name(&self) -> Outcome<String> {
        self.read("name").map(|name| arr::text(&name))
    }

    /// `setName()`.
    pub fn set_name(&self, name: &str) -> Outcome<()> {
        self.write("name", name)
    }

    /// `getContent()`.
    pub fn content(&self) -> Outcome<Option<Content>> {
        self.read("content")
            .map(|content| Content::of_value(&content))
    }

    /// `setContent()`.
    pub fn set_content(&self, content: Option<&Content>) -> Outcome<()> {
        self.kind().set_content(self, content)
    }

    /// `setContent()` of `Field`.
    pub fn set_own_content(&self, content: Option<&Content>) -> Outcome<()> {
        self.write("content", content.map_or(Value::Null, Entity::value))
    }

    /// `getParent()`.
    pub fn parent(&self) -> Outcome<Option<Self>> {
        self.read("parent").map(|parent| Self::of_value(&parent))
    }

    /// `hasParent()`.
    pub fn has_parent(&self) -> Outcome<bool> {
        Ok(!self.read("parent")?.is_null())
    }

    /// `setParent()`.
    pub fn set_parent(&self, parent: Option<&Self>) -> Outcome<()> {
        self.write("parent", parent.map_or(Value::Null, Entity::value))
    }

    /// `getDefinition()`.
    pub fn definition(&self) -> Outcome<PhpArray> {
        let held = self.read("fieldTypeDefinition")?;
        if let Some(definition) = held.as_object().and_then(Collection::of) {
            return Ok(definition.items());
        }
        let name = self.name()?;
        let content = self.content()?;
        let content_type = content.map(|content| content.definition()).transpose()?;
        let definition = match content_type.flatten() {
            Some(content_type) => definition::from_content_type(&name, &content_type, &[]),
            None => definition::from_items(&name, PhpArray::new()),
        };
        self.fill_definition(definition.clone())?;
        Ok(definition)
    }

    /// One setting of the definition.
    pub fn setting(&self, name: &str) -> Outcome<Value> {
        let definition = self.definition()?;
        Ok(definition
            .get_bytes(name.as_bytes())
            .cloned()
            .unwrap_or(Value::Null))
    }

    /// `setDefinition()`.
    pub fn set_definition(&self, name: &str, definition: PhpArray) -> Outcome<()> {
        self.fill_definition(definition::from_items(name, definition))
    }

    fn fill_definition(&self, mut definition: PhpArray) -> Outcome<()> {
        self.kind().complete_definition(&mut definition);
        self.write(
            "fieldTypeDefinition",
            Collection::value(FIELD_TYPE, definition),
        )
    }

    /// `setLabel()`.
    pub fn set_label(&self, label: &str) -> Outcome<()> {
        let mut definition = self.definition()?;
        definition.insert("label", label.into());
        self.fill_definition(definition)
    }

    /// `getDefaultValue()`.
    pub fn default_value(&self) -> Outcome<Value> {
        self.kind().default_value(self)
    }

    /// `getDefaultValue()` of `Field`.
    pub fn defined_default(&self) -> Outcome<Value> {
        self.setting("default")
    }

    /// `definitionAllowsEmpty()`.
    pub fn definition_allows_empty(definition: &PhpArray) -> bool {
        let setting = |name| arr::isset(definition, name).map(Value::is_truthy);
        setting("allow_empty")
            .or_else(|| setting("required").map(|is_required| !is_required))
            .unwrap_or(true)
    }

    /// `allowEmpty()`.
    pub fn allows_empty(&self) -> Outcome<bool> {
        Ok(Self::definition_allows_empty(&self.definition()?))
    }
}

/// The values of a field.
impl Field {
    /// `getValue()`.
    pub fn values(&self) -> Outcome<PhpArray> {
        self.kind().value(self)
    }

    /// `getValue()` of `Field`: the value of the translation.
    pub fn stored_value(&self) -> Outcome<PhpArray> {
        self.translation_to_read()?.values()
    }

    fn translation_to_read(&self) -> Outcome<FieldTranslation> {
        if self.is_translatable()? {
            self.translate(&self.current_locale()?, self.uses_default_locale()?)
        } else {
            self.translate(&self.default_locale()?, false)
        }
    }

    /// `setValue()`.
    pub fn set_value(&self, value: Value) -> Outcome<()> {
        self.kind().set_value(self, value)
    }

    /// `setValue()` of `Field`: stores the value in the translation.
    pub fn store(&self, value: &Value) -> Outcome<()> {
        let locale = self.current_locale()?;
        self.translate(&locale, !self.is_translatable()?)?
            .set_value(value)?;
        self.merge_new_translations()
    }

    /// `get()`: one entry of the value.
    pub fn get(&self, key: &str) -> Outcome<Value> {
        if self.is_new()? {
            let default = self.default_value()?;
            if !default.is_null() {
                return match unwrap(&default) {
                    Value::Array(items) => Ok(arr::isset(&items, key).cloned().unwrap_or_default()),
                    other => Err(FieldError::DefaultIsNoArray {
                        name: self.name()?,
                        kind: other.gettype(),
                    }
                    .into()),
                };
            }
        }
        let values = self.translation_to_read()?.values()?;
        Ok(arr::isset(&values, key).cloned().unwrap_or_default())
    }

    /// `set()`: one entry of the value.
    pub fn set(&self, key: &str, value: Value) -> Outcome<()> {
        let locale = self.current_locale()?;
        let translation = self.translate(&locale, !self.is_translatable()?)?;
        let mut values = translation.values()?;
        values.insert(key, value);
        translation.set_value(&Value::Array(values))
    }

    /// `getParsedValue()`: a list with one item is that item.
    pub fn parsed_value(&self) -> Outcome<Value> {
        self.kind().parsed_value(self)
    }

    /// `getParsedValue()` of `Field`.
    pub fn plain_parsed_value(&self) -> Outcome<Value> {
        let values = self.values()?;
        if values.is_empty() {
            return Ok(Value::Null);
        }
        let only = (values.len() == 1 && !self.is(Role::List))
            .then(|| values.get(&0.into()).cloned())
            .flatten();
        Ok(only.unwrap_or(Value::Array(values)))
    }

    /// `getTwigValue()`: the value for a template.
    pub fn twig_value(&self) -> Outcome<Value> {
        self.kind().twig_value(self)
    }

    /// `getTwigValue()` of `Field`.
    pub fn plain_twig_value(&self) -> Outcome<Value> {
        let value = self.parsed_value()?;
        let Value::String(held) = &value else {
            return Ok(value);
        };
        let definition = self.definition()?;
        let mut held = held.to_string_lossy().into_owned();
        if !arr::is_empty(&definition, "sanitise") {
            held = site::current()?.sanitise(&held);
        }
        held = trim_zero_width_whitespace(&held);
        if !arr::is_empty(&definition, "allow_twig") && has_twig_code(&held) {
            let record = self.read("content")?;
            if let Some(rendered) = site::current()?.render_text(&held, &record)? {
                held = rendered;
            }
        }
        if arr::is_empty(&definition, "allow_html") {
            Ok(held.into())
        } else {
            Ok(markup(&held))
        }
    }

    /// `getApiValue()`.
    pub fn api_value(&self) -> Outcome<Value> {
        self.kind().api_value(self)
    }

    /// `getApiValue()` of `Field`: the value in each locale.
    pub fn plain_api_value(&self) -> Outcome<Value> {
        if !self.is_translatable()? {
            return self.parsed_value();
        }
        let current = self.current_locale()?;
        let mut result = PhpArray::new();
        for translation in self.translations()? {
            let locale = translation.locale()?;
            self.set_current_locale(&locale)?;
            result.insert(locale.as_str(), self.parsed_value()?);
        }
        self.set_current_locale(&current)?;
        Ok(result.into())
    }

    /// `getValueForEditor()` of a set: a field for each entry of its
    /// definition.
    pub fn values_for_editor(&self) -> Outcome<PhpArray> {
        self.kind().values_for_editor(self)
    }

    /// `__toString()`.
    pub fn text(&self) -> Outcome<String> {
        self.kind().text(self)
    }

    /// `__toString()` of `Field`.
    pub fn plain_text(&self) -> Outcome<String> {
        Ok(match self.twig_value()? {
            Value::Array(values) => flat_text(&values),
            value => string_of(&value),
        })
    }

    /// `__call()`: an entry of the value by its name.
    fn entry(&self, name: &str) -> Outcome<Value> {
        let Value::Array(values) = self.twig_value()? else {
            return Ok(Value::Null);
        };
        match values.get_bytes(name.as_bytes()) {
            Some(value) => match Self::of_value(value) {
                Some(child) => child.twig_value(),
                None => Ok(value.clone()),
            },
            None => Ok(Value::Null),
        }
    }
}

/// `BoltTranslatableTrait`: the values in the locales.
impl Field {
    /// `isTranslatable()`.
    pub fn is_translatable(&self) -> Outcome<bool> {
        self.kind().is_translatable(self)
    }

    /// `isTranslatable()` of `Field`.
    pub fn is_localized(&self) -> Outcome<bool> {
        Ok(matches!(self.setting("localize")?, Value::Bool(true)))
    }

    /// `getCurrentLocale()`.
    pub fn current_locale(&self) -> Outcome<String> {
        let locale = arr::text(&self.read("currentLocale")?);
        if locale.is_empty() || locale == "0" {
            self.default_locale()
        } else {
            Ok(locale)
        }
    }

    /// `setCurrentLocale()`.
    pub fn set_current_locale(&self, locale: &str) -> Outcome<()> {
        self.write("currentLocale", locale)
    }

    /// `getDefaultLocale()`.
    pub fn default_locale(&self) -> Outcome<String> {
        self.read("defaultLocale").map(|locale| arr::text(&locale))
    }

    /// `setDefaultLocale()`.
    pub fn set_default_locale(&self, locale: &str) -> Outcome<()> {
        self.write("defaultLocale", locale)
    }

    /// `setLocale()`: `None` is the default locale.
    pub fn set_locale(&self, locale: Option<&str>) -> Outcome<()> {
        self.kind().set_locale(self, locale)
    }

    /// `setLocale()` of `Field`.
    pub fn set_own_locale(&self, locale: Option<&str>) -> Outcome<()> {
        match locale {
            Some(locale) => self.set_current_locale(locale),
            None => self.set_current_locale(&self.default_locale()?),
        }
    }

    /// Runs `read` with another locale, and sets the locale back.
    pub fn in_locale<T>(&self, locale: &str, read: impl FnOnce() -> Outcome<T>) -> Outcome<T> {
        let current = self.current_locale()?;
        self.set_locale(Some(locale))?;
        let value = read()?;
        self.set_locale(Some(&current))?;
        Ok(value)
    }

    fn uses_default_locale(&self) -> Outcome<bool> {
        self.read("useDefaultLocale").map(|value| value.is_truthy())
    }

    /// `setUseDefaultLocale()`.
    pub fn set_uses_default_locale(&self, uses: bool) -> Outcome<()> {
        self.write("useDefaultLocale", uses)
    }

    /// The collection in a property, made when there is none.
    fn collection(&self, name: &str) -> Outcome<Value> {
        let held = self.read(name)?;
        if !held.is_null() {
            return Ok(held);
        }
        let new = ArrayCollectionObject::value(PhpArray::new());
        self.write(name, new.clone())?;
        Ok(new)
    }

    /// `getTranslations()`.
    pub fn translations(&self) -> Outcome<Vec<FieldTranslation>> {
        translations_in(&self.collection("translations")?)
    }

    fn find_translation(&self, locale: &str, with_new: bool) -> Outcome<Option<FieldTranslation>> {
        let found = run_now(collection_object::get(
            &self.collection("translations")?,
            locale,
        ))?;
        if !found.is_null() || !with_new {
            return Ok(FieldTranslation::of_value(&found));
        }
        let new = self.collection("newTranslations")?;
        let found = run_now(collection_object::get(&new, locale))?;
        Ok(FieldTranslation::of_value(&found))
    }

    /// `translate()`: the translation for a locale. A new one when there is
    /// none.
    pub fn translate(&self, locale: &str, with_fallback: bool) -> Outcome<FieldTranslation> {
        let found = self.find_translation(locale, true)?;
        if let Some(found) = &found
            && !found.is_empty()?
        {
            return Ok(found.clone());
        }
        if with_fallback && let Some(fallback) = self.fallback_translation(locale)? {
            return Ok(fallback);
        }
        if let Some(found) = found {
            return Ok(found);
        }
        let translation = FieldTranslation::new(locale)?;
        run_now(collection_object::set(
            &self.collection("newTranslations")?,
            locale,
            translation.value(),
        ))?;
        translation.set_translatable(self)?;
        Ok(translation)
    }

    /// `resolveFallbackTranslation()`: that of `pt` for `pt_BR`, or that of
    /// the default locale.
    fn fallback_translation(&self, locale: &str) -> Outcome<Option<FieldTranslation>> {
        if let Some((language, _)) = locale.rsplit_once('_')
            && let Some(found) = self.find_translation(language, true)?
            && !found.is_empty()?
        {
            return Ok(Some(found));
        }
        self.find_translation(&self.default_locale()?, false)
    }

    /// `addTranslation()`.
    pub fn add_translation(&self, translation: &FieldTranslation) -> Outcome<()> {
        run_now(collection_object::set(
            &self.collection("translations")?,
            translation.locale()?.as_str(),
            translation.value(),
        ))?;
        translation.set_translatable(self)
    }

    /// `mergeNewTranslations()`.
    pub fn merge_new_translations(&self) -> Outcome<()> {
        let translations = self.collection("translations")?;
        let new = self.collection("newTranslations")?;
        for translation in translations_in(&new)? {
            let value = translation.value();
            let is_known = run_now(collection_object::contains(&translations, &value))?;
            if !is_known && !translation.is_empty()? {
                self.add_translation(&translation)?;
                run_now(collection_object::remove_element(&new, &value))?;
            }
        }
        for translation in translations_in(&translations)? {
            if translation.is_empty()? {
                run_now(collection_object::remove_element(
                    &translations,
                    &translation.value(),
                ))?;
            }
        }
        Ok(())
    }
}

fn translations_in(collection: &Value) -> Outcome<Vec<FieldTranslation>> {
    let values = run_now(collection_object::get_values(collection))?;
    Ok(values
        .iter()
        .filter_map(FieldTranslation::of_value)
        .collect())
}

/// A value of a field as a text.
fn string_of(value: &Value) -> String {
    match value {
        Value::Bool(value) => (if *value { "1" } else { "" }).to_owned(),
        other => other
            .to_php_string_or_stringable()
            .map_or_default(|text| text.to_string_lossy().into_owned()),
    }
}

/// `implode('', Arr::flatten($value))`.
fn flat_text(values: &PhpArray) -> String {
    values
        .values()
        .map(|value| match unwrap(value) {
            Value::Array(values) => flat_text(&values),
            other => string_of(&other),
        })
        .collect()
}

/// `new Markup($html, 'UTF-8')`.
fn markup(html: &str) -> Value {
    Value::new_object(Markup::new(html, "UTF-8"))
}

/// Whether the text can have Twig code: `/{[{%#]/`.
fn has_twig_code(text: &str) -> bool {
    ["{{", "{%", "{#"].iter().any(|mark| text.contains(mark))
}

/// `FieldFillListener::trimZeroWidthWhitespace()`: removes a character without
/// a width between two braces.
pub fn trim_zero_width_whitespace(text: &str) -> String {
    static PATTERN: LazyLock<Option<Regex>> =
        LazyLock::new(|| Regex::new(r"([{}])[\x{200B}-\x{200D}\x{FEFF}]([{}])").ok());
    match &*PATTERN {
        Some(pattern) if !text.is_ascii() => pattern.replace_all(text, "$1$2").into_owned(),
        _ => text.to_owned(),
    }
}

/// The mapping and the methods.
pub(super) fn declare() {
    let mut map = PhpArray::new();
    map.insert("generic", Field::CLASS.into());
    for kind in kind::all() {
        map.insert(kind.name(), kind.class().into());
    }
    EntityClass::new(Field::CLASS)
        .implements(FIELD_INTERFACE)
        .implements("Stringable")
        .attribute(InheritanceType {
            value: "SINGLE_TABLE".to_owned(),
        })
        .attribute(DiscriminatorColumn {
            name: Some("type".to_owned()),
            r#type: Some("string".to_owned()),
            length: Some(191),
            ..DiscriminatorColumn::default()
        })
        .attribute(DiscriminatorMap { value: map })
        .id(Value::Int(0))
        .public_column("name", text(191))
        .column(
            "sortorder",
            Type::Of("int"),
            Value::Int(0),
            column("integer"),
        )
        .column(
            "version",
            Type::Nullable("int"),
            Value::Null,
            nullable(column("integer")),
        )
        .mapped(
            "content",
            Type::Nullable(Content::CLASS),
            Value::Null,
            vec![
                ManyToOne {
                    target_entity: Some(Content::CLASS.to_owned()),
                    fetch: "EAGER".to_owned(),
                    inversed_by: Some("fields".to_owned()),
                    ..ManyToOne::default()
                }
                .into(),
                JoinColumn(JoinColumnProperties {
                    nullable: Some(false),
                    ..JoinColumnProperties::default()
                })
                .into(),
            ],
        )
        .mapped(
            "parent",
            Type::Nullable(Field::CLASS),
            Value::Null,
            vec![
                ManyToOne {
                    target_entity: Some(Field::CLASS.to_owned()),
                    cascade: cascade(&["persist"]),
                    ..ManyToOne::default()
                }
                .into(),
                JoinColumn(JoinColumnProperties {
                    on_delete: "CASCADE".into(),
                    ..JoinColumnProperties::default()
                })
                .into(),
            ],
        )
        .mapped(
            "translations",
            Type::Nullable("Doctrine\\Common\\Collections\\Collection"),
            Value::Null,
            vec![
                OneToMany {
                    target_entity: Some(FieldTranslation::CLASS.to_owned()),
                    mapped_by: Some("translatable".to_owned()),
                    index_by: Some("locale".to_owned()),
                    cascade: cascade(&["persist", "remove"]),
                    orphan_removal: true,
                    ..OneToMany::default()
                }
                .into(),
            ],
        )
        .plain("newTranslations", Type::Nullable("object"), Value::Null)
        .plain("currentLocale", Type::Nullable("string"), Value::Null)
        .plain("defaultLocale", Type::Of("string"), "en".into())
        .plain("fieldTypeDefinition", Type::Nullable("object"), Value::Null)
        .plain("useDefaultLocale", Type::Of("bool"), Value::Bool(true))
        // The properties of the types that have a list of fields.
        .plain("fields", Type::Of("array"), PhpArray::new().into())
        .plain("iteratorCursor", Type::Of("int"), Value::Int(0))
        .register();
    declare_kinds();
    register_values();
    register_locales();
    register_links();
}

fn declare_kinds() {
    for kind in kind::all() {
        let mut class = EntityClass::new(kind.class()).extends(Field::CLASS);
        for role in kind.roles() {
            class = class.implements(role.interface());
        }
        class.register();
        let class = kind.class();
        if kind.roles().contains(&Role::Iterator) {
            register_iterator(class);
        }
        if kind.roles().contains(&Role::Countable) {
            on_class::<Field>(class, "count", |field, _| {
                let is_empty = arr::is_empty(&field.values()?, "filename");
                Ok(Value::Int(i64::from(!is_empty)))
            });
        }
        kind.register_methods();
    }
}

/// `IterableFieldTrait`.
fn register_iterator(class: &str) {
    let on = |name, body: fn(&Field) -> Outcome<Value>| {
        on_class::<Field>(class, name, move |field, _| body(field));
    };
    let count = |field: &Field| {
        let count = field.values()?.len();
        Ok(Value::Int(i64::try_from(count).unwrap_or(i64::MAX)))
    };
    on("count", count);
    on("length", count);
    on("key", |field| field.read("iteratorCursor"));
    on("valid", |field| {
        Ok(Value::Bool(field.at_cursor()?.is_some()))
    });
    on("current", |field| {
        Ok(field.at_cursor()?.unwrap_or_default())
    });
    on("next", |field| {
        let Value::Int(cursor) = field.read("iteratorCursor")? else {
            return Ok(Value::Null);
        };
        field.write("iteratorCursor", cursor.saturating_add(1))?;
        Ok(Value::Null)
    });
    on("rewind", |field| {
        field.write("fields", field.values()?)?;
        field.write("iteratorCursor", 0)?;
        Ok(Value::Null)
    });
}

fn register_values() {
    on::<Field>("getId", |field, _| field.id());
    on::<Field>("isNew", |field, _| field.is_new().map(Value::Bool));
    on::<Field>("getName", |field, _| field.name().map(Value::from));
    on::<Field>("getType", |field, _| Ok(field.kind().name().into()));
    on::<Field>("getValue", |field, _| field.values().map(Value::Array));
    on::<Field>("getParsedValue", |field, _| field.parsed_value());
    on::<Field>("getTwigValue", |field, _| field.twig_value());
    on::<Field>("getApiValue", |field, _| field.api_value());
    on::<Field>("getDefaultValue", |field, _| field.default_value());
    on::<Field>("__toString", |field, _| field.text().map(Value::from));
    on::<Field>("__call", |field, call| {
        field.entry(&arr::text(&call.argument(0)))
    });
    on::<Field>("get", |field, call| {
        field.get(&arr::text(&call.argument(0)))
    });
    on::<Field>("getDefinition", |field, _| {
        field.definition()?;
        field.read("fieldTypeDefinition")
    });
    on::<Field>("allowEmpty", |field, _| {
        field.allows_empty().map(Value::Bool)
    });
    on::<Field>("isContentSelect", |_, _| Ok(Value::Bool(false)));
    on::<Field>("setValue", |field, call| {
        field.set_value(call.argument(0))?;
        Ok(field.value())
    });
    on::<Field>("setName", |field, call| {
        field.set_name(&arr::text(&call.argument(0)))?;
        Ok(field.value())
    });
    on::<Field>("setLabel", |field, call| {
        field.set_label(&arr::text(&call.argument(0)))?;
        Ok(field.value())
    });
}

fn register_locales() {
    let text = |value: Outcome<String>| value.map(Value::from);
    on::<Field>("getLocale", move |field, _| text(field.current_locale()));
    on::<Field>("getCurrentLocale", move |field, _| {
        text(field.current_locale())
    });
    on::<Field>("getDefaultLocale", move |field, _| {
        text(field.default_locale())
    });
    on::<Field>("setLocale", |field, call| {
        let locale = call.argument(0);
        let locale = (!locale.is_null()).then(|| arr::text(&locale));
        field.set_locale(locale.as_deref())?;
        Ok(field.value())
    });
    on::<Field>("setCurrentLocale", |field, call| {
        field.set_current_locale(&arr::text(&call.argument(0)))?;
        Ok(Value::Null)
    });
    on::<Field>("isTranslatable", |field, _| {
        field.is_translatable().map(Value::Bool)
    });
    on::<Field>("useDefaultLocale", |field, _| {
        field.uses_default_locale().map(Value::Bool)
    });
    on::<Field>("setUseDefaultLocale", |field, call| {
        field.set_uses_default_locale(call.argument(0).is_truthy())?;
        Ok(Value::Null)
    });
    on::<Field>("setDefaultLocale", |field, call| {
        field.set_default_locale(&arr::text(&call.argument(0)))?;
        Ok(Value::Null)
    });
    on::<Field>("getTranslations", |field, _| {
        field.collection("translations")
    });
}

fn register_links() {
    crate::entity::accessors::<Field>(&["sortorder", "version"]);
    on::<Field>("getContent", |field, _| field.read("content"));
    on::<Field>("setContent", |field, call| {
        field.set_content(Content::of_value(&call.argument(0)).as_ref())?;
        Ok(field.value())
    });
    on::<Field>("getParent", |field, _| field.read("parent"));
    on::<Field>("hasParent", |field, _| field.has_parent().map(Value::Bool));
    on::<Field>("setParent", |field, call| {
        field.set_parent(Field::of_value(&call.argument(0)).as_ref())?;
        Ok(field.value())
    });
}

impl Field {
    /// The item that a loop is at.
    fn at_cursor(&self) -> Outcome<Option<Value>> {
        let (Value::Array(fields), Value::Int(cursor)) =
            (self.read("fields")?, self.read("iteratorCursor")?)
        else {
            return Ok(None);
        };
        Ok(fields.get(&cursor.into()).cloned())
    }
}
