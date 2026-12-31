//! Port of `src/Entity/Content.php` and `ContentLocalizeTrait.php`: a record.

use php2rs_compatibility_tools::value::{PhpArray, Value};
use php2rs_doctrine_orm::collection_object;
use php2rs_doctrine_orm::object::construct;

mod declaration;
mod methods;

use crate::configuration::content;
use crate::entity::field::Field;
use crate::entity::field::kind::Role;
use crate::entity::relation::Relation;
use crate::entity::taxonomy::Taxonomy;
use crate::entity::user::User;
use crate::entity::{Entity, Outcome, dates, entity, list, status};
use crate::error::FieldError;
use crate::excerpt::excerpt;
use crate::presentation;
use crate::support::arr;
use crate::support::collection::{COLLECTION, CONTENT_TYPE, Collection};

/// The length of the column with the text for lists.
const TEXT_LENGTH: i64 = 191;

/// A text of `getExtras()`, as long as its column.
fn short_text(text: &str) -> String {
    excerpt(text, TEXT_LENGTH, None)
}

entity! {
    /// A record of a content type.
    Content, "Bolt\\Entity\\Content"
}

pub(super) fn declare() {
    declaration::declare();
    methods::register();
}

/// The record itself.
impl Content {
    /// `new Content()`.
    pub fn new() -> Outcome<Self> {
        construct(Self::CLASS, &[]).map(Self::from_object)
    }

    /// `new Content($contentTypeDefinition)`.
    pub fn of_type(definition: PhpArray) -> Outcome<Self> {
        let content = Self::new()?;
        content.write("contentType", arr::text_of(&definition, "slug"))?;
        content.set_definition(definition)?;
        content.set_field_value("slug", "".into(), None)?;
        Ok(content)
    }

    /// `getId()`: `None` for a new record.
    pub fn id(&self) -> Outcome<Option<i64>> {
        Ok(match self.read("id")? {
            Value::Int(id) => Some(id),
            _ => None,
        })
    }

    /// `__toString()`.
    pub fn text(&self) -> Outcome<String> {
        let name = match self.definition()? {
            Some(_) => self.content_type_singular_name()?,
            None => "Content".to_owned(),
        };
        Ok(match self.id()? {
            Some(id) if id != 0 => format!("{name} #{id}"),
            _ => format!("New {name}"),
        })
    }

    /// `getCacheKey()`.
    pub fn cache_key(&self, locale: Option<&str>) -> Outcome<String> {
        let id = self.id()?.unwrap_or(0);
        let suffix = locale.map_or_else(String::new, |locale| format!("-{locale}"));
        Ok(format!("record-{id:05}{suffix}"))
    }

    /// `getAuthor()`.
    pub fn author(&self) -> Outcome<Option<User>> {
        self.read("author").map(|author| User::of_value(&author))
    }

    /// `getStatus()`: the default status of the content type when the record
    /// has a wrong one.
    pub fn status(&self) -> Outcome<String> {
        let held = arr::text(&self.read("status")?);
        if status::is_valid(&held) {
            return Ok(held);
        }
        let status = arr::text_of(&self.initialized()?, "default_status");
        self.write("status", status.as_str())?;
        Ok(status)
    }

    /// `setStatus()`.
    pub fn set_status(&self, status: &str) -> Outcome<()> {
        if status::is_valid(status) {
            self.write("status", status)?;
        }
        if status == status::PUBLISHED && self.read("publishedAt")?.is_null() {
            self.set_date("publishedAt", &dates::now())?;
        }
        Ok(())
    }

    /// `getCreatedAt()` and the like: a date as a local time.
    pub fn date(&self, name: &str) -> Outcome<Value> {
        self.read(name).map(|date| dates::from_database(&date))
    }

    /// `setCreatedAt()` and the like.
    pub fn set_date(&self, name: &str, date: &Value) -> Outcome<()> {
        self.write(name, dates::to_utc(date))
    }
}

/// The content type of the record.
impl Content {
    /// `getContentType()`: the slug that the database has.
    pub fn content_type(&self) -> Outcome<String> {
        self.read("contentType").map(|name| arr::text(&name))
    }

    /// `getDefinition()`.
    pub fn definition(&self) -> Outcome<Option<PhpArray>> {
        let held = self.read("contentTypeDefinition")?;
        let definition = held.as_object().and_then(Collection::of);
        Ok(definition.map(Collection::items))
    }

    /// The definition, or the exception for a record that has none.
    fn initialized(&self) -> Outcome<PhpArray> {
        Ok(self.definition()?.ok_or(FieldError::NotInitialized)?)
    }

    /// `setDefinition()`.
    pub fn set_definition(&self, definition: PhpArray) -> Outcome<()> {
        self.write(
            "contentTypeDefinition",
            Collection::value(CONTENT_TYPE, definition),
        )
    }

    /// `setDefinitionFromContentTypesConfig()`: also adds the fields that
    /// have a default value.
    pub fn set_definition_from(&self, types: &PhpArray) -> Outcome<()> {
        let definition = content::content_type(&self.content_type()?, types);
        self.set_definition(definition.clone())?;
        if self.id()?.unwrap_or(0) == 0 {
            let status = arr::isset(&definition, "default_status")
                .map_or_else(|| status::PUBLISHED.to_owned(), arr::text);
            self.set_status(&status)?;
        }
        for (key, item) in &arr::isset(&definition, "fields").map_or_default(arr::cast) {
            let item = arr::cast(item);
            let name = arr::key_text(key);
            if arr::isset(&item, "default").is_none() || self.has_field(&name)? {
                continue;
            }
            let field = Field::from_definition(&item, &name, "")?;
            field.set_value(field.default_value()?)?;
            if !self.has_field(&field.name()?)? {
                self.add_field(&field)?;
            }
        }
        Ok(())
    }

    /// `getContentTypeSlug()`.
    pub fn content_type_slug(&self) -> Outcome<String> {
        Ok(arr::text_of(&self.initialized()?, "slug"))
    }

    /// `getContentTypeSingularSlug()`.
    pub fn content_type_singular_slug(&self) -> Outcome<String> {
        Ok(arr::text_of(&self.initialized()?, "singular_slug"))
    }

    /// `getContentTypeName()`.
    pub fn content_type_name(&self) -> Outcome<String> {
        self.type_text("name", "slug")
    }

    /// `getContentTypeSingularName()`.
    pub fn content_type_singular_name(&self) -> Outcome<String> {
        self.type_text("singular_name", "slug")
    }

    /// `getContentTypeIcon()`.
    pub fn content_type_icon(&self) -> Outcome<String> {
        self.type_text("icon_one", "icon_many")
    }

    /// `$definition->get($name) ?: $definition->get($other)`.
    fn type_text(&self, name: &str, other: &str) -> Outcome<String> {
        let definition = self.initialized()?;
        let name = if arr::is_empty(&definition, name) {
            other
        } else {
            name
        };
        Ok(arr::text_of(&definition, name))
    }

    /// The locales of the content type; none when it has one language.
    pub fn content_type_locales(&self) -> Outcome<Vec<String>> {
        let locales = arr::isset(&self.initialized()?, "locales").map_or_default(arr::cast);
        Ok(locales.values().map(arr::text).collect())
    }

    /// `getLocales()`.
    pub fn locales(&self) -> Outcome<Value> {
        let locales = self.content_type_locales()?.into_iter().map(Value::from);
        Ok(Collection::value(COLLECTION, PhpArray::list(locales)))
    }

    /// `setTitle()`: the column with the title.
    pub fn set_title(&self) -> Outcome<()> {
        self.write("title", short_text(&presentation::extra_title(self)?))
    }

    /// `setListFormat()`: the text of the record in lists.
    pub fn set_list_format(&self) -> Outcome<()> {
        self.write(
            "listFormat",
            short_text(&presentation::extra_list_format(self)?),
        )
    }

    /// `getDefaultLocale()`: the first locale of the content type.
    pub fn default_locale(&self) -> Outcome<String> {
        let mut locales = self.content_type_locales()?;
        Ok(if locales.is_empty() {
            String::new()
        } else {
            locales.swap_remove(0)
        })
    }

    /// `getContentTypeDefaultLocale()`.
    pub fn content_type_default_locale(&self) -> Outcome<String> {
        let mut locales = self.content_type_locales()?.into_iter();
        Ok(locales.next().ok_or(FieldError::NoLocales)?)
    }
}

/// The fields of the record.
impl Content {
    /// `getRawFields()`: all fields, also those in other fields.
    pub fn raw_fields(&self) -> Outcome<Vec<Field>> {
        list::elements(&self.read("fields")?)
    }

    /// `getFields()`: the fields in the definition that are not in another
    /// field.
    pub fn fields(&self) -> Outcome<Vec<Field>> {
        list::elements(&self.own_fields()?)
    }

    /// `standaloneFieldsFilter()`.
    fn own_fields(&self) -> Outcome<Value> {
        let definition = self.definition()?;
        let names: Vec<String> = definition
            .as_ref()
            .and_then(|definition| arr::isset(definition, "fields"))
            .map_or_default(arr::cast)
            .keys()
            .map(arr::key_text)
            .collect();
        list::filter(&self.read("fields")?, |field: &Field| {
            Ok(!field.has_parent()? && (names.is_empty() || names.contains(&field.name()?)))
        })
    }

    /// The field with this name, `None` when the record has none.
    pub fn find_field(&self, name: &str) -> Outcome<Option<Field>> {
        for field in self.raw_fields()? {
            if field.name()? == name && !field.has_parent()? {
                return Ok(Some(field));
            }
        }
        Ok(None)
    }

    /// `hasField()`.
    pub fn has_field(&self, name: &str) -> Outcome<bool> {
        self.find_field(name).map(|field| field.is_some())
    }

    /// `hasField($name, true)`: also compares the type of the field with the
    /// one in the definition.
    pub fn has_field_of_defined_type(&self, name: &str) -> Outcome<bool> {
        let Some(field) = self.find_field(name)? else {
            return Ok(false);
        };
        let definition = self.field_definition(name)?.unwrap_or_default();
        Ok(arr::text_of(&definition, "type") == field.kind().name())
    }

    /// `getField()`.
    pub fn field(&self, name: &str) -> Outcome<Field> {
        let found = self.find_field(name)?;
        Ok(found.ok_or_else(|| FieldError::Missing(name.to_owned()))?)
    }

    /// The definition of a field in the content type.
    pub fn field_definition(&self, name: &str) -> Outcome<Option<PhpArray>> {
        let fields = arr::isset(&self.initialized()?, "fields").map_or_default(arr::cast);
        Ok(arr::isset(&fields, name).map(arr::cast))
    }

    /// `hasFieldDefined()`.
    pub fn has_field_defined(&self, name: &str) -> Outcome<bool> {
        self.field_definition(name)
            .map(|definition| definition.is_some())
    }

    /// `getFieldValue()`: `null` when the record does not have the field.
    pub fn field_value(&self, name: &str) -> Outcome<Value> {
        match self.find_field(name)? {
            Some(field) => field.parsed_value(),
            None => Ok(Value::Null),
        }
    }

    /// `setFieldValue()`.
    pub fn set_field_value(&self, name: &str, value: Value, locale: Option<&str>) -> Outcome<()> {
        let field = match self.find_field(name)? {
            Some(field) => field,
            None => self.add_field_by_name(name)?,
        };
        if locale.is_some() {
            field.set_locale(locale)?;
        }
        field.set_value(value)
    }

    /// `addField()`.
    pub fn add_field(&self, field: &Field) -> Outcome<()> {
        let name = field.name()?;
        if !field.has_parent()? && self.has_field(&name)? {
            return Err(FieldError::Duplicate(name).into());
        }
        collection_object::add(&self.read("fields")?, field.value())?;
        field.set_content(Some(self))
    }

    /// `addFieldByName()`.
    pub fn add_field_by_name(&self, name: &str) -> Outcome<Field> {
        let Some(definition) = self.field_definition(name)? else {
            let content_type = self.initialized()?;
            return Err(FieldError::Undefined {
                field: name.to_owned(),
                slug: arr::text_of(&content_type, "slug"),
                name: arr::text_of(&content_type, "name"),
            }
            .into());
        };
        let field = Field::from_definition(&definition, name, "")?;
        self.add_field(&field)?;
        Ok(field)
    }

    /// `removeField()`.
    pub fn remove_field(&self, field: &Field) -> Outcome<()> {
        list::remove(&self.read("fields")?, field)?;
        if field
            .content()?
            .is_some_and(|content| content.is_same(self))
        {
            field.set_content(None)?;
        }
        Ok(())
    }

    /// `getSlug()`: the id for a content type without a slug.
    ///
    /// `None` when the record has no slug in the locale.
    pub fn slug(&self, locale: Option<&str>) -> Outcome<Option<String>> {
        let Some(field) = self.find_field("slug")? else {
            return Ok(Some(
                self.id()?.map_or_else(String::new, |id| id.to_string()),
            ));
        };
        let read = || {
            let slug = field.parsed_value()?;
            Ok((!slug.is_null()).then(|| arr::text(&slug)))
        };
        let slug = match locale {
            Some(locale) => field.in_locale(locale, read)?,
            None => read()?,
        };
        if slug.as_deref() == Some("") {
            return field.in_locale(&field.default_locale()?, read);
        }
        Ok(slug)
    }

    /// `__call()`: a field by its name, as a template gets it. `null` when
    /// the record does not have the field.
    pub fn template_field(&self, name: &str) -> Outcome<Value> {
        let Some(field) = self.find_field(name)? else {
            return Ok(Value::Null);
        };
        let is_scalar = field.is(Role::Excerptable) || field.is(Role::ScalarCastable);
        if is_scalar && field.kind().name() != "set" {
            field.twig_value()
        } else {
            Ok(field.value())
        }
    }

    /// `getFieldValues()`: the values for the API.
    pub fn field_values(&self) -> Outcome<PhpArray> {
        let definition = self.definition()?;
        let defined = definition
            .as_ref()
            .and_then(|definition| arr::isset(definition, "fields"));
        let mut values = PhpArray::new();
        if let Some(defined) = defined {
            for (key, definition) in &arr::cast(defined) {
                let name = arr::key_text(key);
                let field = match self.find_field(&name)? {
                    Some(field) => field,
                    None => Field::from_definition(&arr::cast(definition), &name, "")?,
                };
                values.insert(key.clone(), field.api_value()?);
            }
        } else {
            for field in self.fields()? {
                values.insert(field.name()?.as_str(), field.api_value()?);
            }
        }
        if values.get_bytes(b"slug").is_none() {
            values.insert("slug", self.slug(None)?.map_or(Value::Null, Value::from));
        }
        Ok(values)
    }
}

/// The taxonomies and the relations of the record.
impl Content {
    /// `getTaxonomies()`: those of one taxonomy, or all.
    pub fn taxonomies(&self, kind: Option<&str>) -> Outcome<Vec<Taxonomy>> {
        list::elements(&self.taxonomies_of(kind)?)
    }

    fn taxonomies_of(&self, kind: Option<&str>) -> Outcome<Value> {
        let all = self.read("taxonomies")?;
        match kind {
            Some(kind) if !kind.is_empty() => {
                list::filter(&all, |taxonomy: &Taxonomy| Ok(taxonomy.kind()? == kind))
            }
            _ => Ok(all),
        }
    }

    /// `hasTaxonomyDefined()`.
    pub fn has_taxonomy_defined(&self, name: &str) -> Outcome<bool> {
        let taxonomies = arr::isset(&self.initialized()?, "taxonomy").map_or_default(arr::cast);
        Ok(taxonomies.values().any(|item| arr::text(item) == name))
    }

    /// `getTaxonomyValues()`: the names by taxonomy and slug.
    pub fn taxonomy_values(&self) -> Outcome<PhpArray> {
        let mut values = PhpArray::new();
        for taxonomy in self.taxonomies(None)? {
            let kind = taxonomy.kind()?;
            let mut names = arr::isset(&values, &kind).map_or_default(arr::cast);
            names.insert(taxonomy.slug()?.as_str(), taxonomy.name()?.into());
            values.insert(kind.as_str(), names.into());
        }
        Ok(values)
    }

    /// `addTaxonomy()`.
    pub fn add_taxonomy(&self, taxonomy: &Taxonomy) -> Outcome<()> {
        if list::add_new(&self.read("taxonomies")?, taxonomy)? {
            taxonomy.add_content(self)?;
        }
        Ok(())
    }

    /// `removeTaxonomy()`.
    pub fn remove_taxonomy(&self, taxonomy: &Taxonomy) -> Outcome<()> {
        if list::remove(&self.read("taxonomies")?, taxonomy)? {
            taxonomy.remove_content(self)?;
        }
        Ok(())
    }

    /// `getRelationsFromThisContent()`.
    pub fn relations_from(&self) -> Outcome<Vec<Relation>> {
        list::elements(&self.read("relationsFromThisContent")?)
    }

    /// `addRelationsFromThisContent()`.
    pub fn add_relation_from(&self, relation: &Relation) -> Outcome<()> {
        if list::add_new(&self.read("relationsFromThisContent")?, relation)? {
            relation.write("fromContent", self.value())?;
        }
        Ok(())
    }

    /// `addRelationsToThisContent()`.
    pub fn add_relation_to(&self, relation: &Relation) -> Outcome<()> {
        if list::add_new(&self.read("relationsToThisContent")?, relation)? {
            relation.write("toContent", self.value())?;
        }
        Ok(())
    }

    /// `removeRelationsFromThisContent()`.
    pub fn remove_relation_from(&self, relation: &Relation) -> Outcome<()> {
        let is_removed = list::remove(&self.read("relationsFromThisContent")?, relation)?;
        let from = relation.source()?;
        if is_removed && from.is_some_and(|content| content.is_same(self)) {
            relation.write("fromContent", Value::Null)?;
        }
        Ok(())
    }

    /// `removeRelationsToThisContent()`.
    pub fn remove_relation_to(&self, relation: &Relation) -> Outcome<()> {
        let is_removed = list::remove(&self.read("relationsToThisContent")?, relation)?;
        let to = relation.target()?;
        if is_removed && to.is_some_and(|content| content.is_same(self)) {
            relation.write("toContent", Value::Null)?;
        }
        Ok(())
    }
}
