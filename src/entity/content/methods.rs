//! The methods of `src/Entity/Content.php` for templates, forms and the ORM.

use php2rs_compatibility_tools::value::{PhpArray, Value};

use super::Content;
use crate::entity::field::Field;
use crate::entity::{Entity, Outcome, accessors, dates, list, on, status};
use crate::presentation;
use crate::support::arr;
use crate::support::str::ucfirst;

pub(super) fn register() {
    register_record();
    register_type();
    register_fields();
    register_links();
    register_computed();
}

/// The text of an argument, `None` for `null`.
fn optional(value: &Value) -> Option<String> {
    (!value.is_null()).then(|| arr::text(value))
}

fn register_record() {
    accessors::<Content>(&["id", "contentType", "author"]);
    on::<Content>("__construct", |this, _| {
        this.write("createdAt", dates::to_utc(&dates::now()))?;
        this.write("status", status::DRAFT)?;
        for name in [
            "taxonomies",
            "fields",
            "relationsFromThisContent",
            "relationsToThisContent",
        ] {
            this.write(name, list::empty())?;
        }
        Ok(Value::Null)
    });
    on::<Content>("__toString", |this, _| this.text().map(Value::from));
    on::<Content>("getCacheKey", |this, call| {
        let locale = optional(&call.argument(0));
        this.cache_key(locale.as_deref()).map(Value::from)
    });
    on::<Content>("getStatus", |this, _| this.status().map(Value::from));
    on::<Content>("setStatus", |this, call| {
        this.set_status(&arr::text(&call.argument(0)))?;
        Ok(this.value())
    });
    on::<Content>("getStatuses", |_, _| {
        Ok(PhpArray::list(status::ALL.map(Value::from)).into())
    });
    for name in ["createdAt", "modifiedAt", "publishedAt", "depublishedAt"] {
        let suffix = ucfirst(name);
        on::<Content>(&format!("get{suffix}"), move |this, _| this.date(name));
        on::<Content>(&format!("set{suffix}"), move |this, call| {
            this.set_date(name, &call.argument(0))?;
            Ok(this.value())
        });
    }
    on::<Content>("updateModifiedAt", |this, _| {
        this.set_date("modifiedAt", &dates::now())?;
        Ok(Value::Null)
    });
    on::<Content>("getListFormat", |this, _| this.read("listFormat"));
    on::<Content>("setTitle", |this, _| {
        this.set_title()?;
        Ok(this.value())
    });
    on::<Content>("setListFormat", |this, _| {
        this.set_list_format()?;
        Ok(this.value())
    });
    on::<Content>("getSlug", |this, call| {
        let locale = optional(&call.argument(0));
        this.slug(locale.as_deref())
            .map(|slug| slug.map_or(Value::Null, Value::from))
    });
}

fn register_type() {
    let text = |name, read: fn(&Content) -> Outcome<String>| {
        on::<Content>(name, move |this, _| read(this).map(Value::from));
    };
    text("getContentTypeSlug", Content::content_type_slug);
    text(
        "getContentTypeSingularSlug",
        Content::content_type_singular_slug,
    );
    text("getContentTypeName", Content::content_type_name);
    text(
        "getContentTypeSingularName",
        Content::content_type_singular_name,
    );
    text("getContentTypeIcon", Content::content_type_icon);
    text(
        "getContentTypeDefaultLocale",
        Content::content_type_default_locale,
    );
    text("getDefaultLocale", Content::default_locale);
    on::<Content>("getDefinition", |this, _| {
        this.read("contentTypeDefinition")
    });
    on::<Content>("hasContentTypeLocales", |this, _| {
        Ok(Value::Bool(!this.content_type_locales()?.is_empty()))
    });
    on::<Content>("getLocales", |this, _| this.locales());
}

fn register_fields() {
    on::<Content>("__call", |this, call| {
        this.template_field(&arr::text(&call.argument(0)))
    });
    on::<Content>("getRawFields", |this, _| this.read("fields"));
    on::<Content>("getFields", |this, _| this.own_fields());
    on::<Content>("getFieldValues", |this, _| {
        this.field_values().map(Value::Array)
    });
    on::<Content>("getFieldValue", |this, call| {
        this.field_value(&arr::text(&call.argument(0)))
    });
    on::<Content>("setFieldValue", |this, call| {
        let locale = optional(&call.argument(2));
        let name = arr::text(&call.argument(0));
        this.set_field_value(&name, call.argument(1), locale.as_deref())?;
        Ok(Value::Null)
    });
    on::<Content>("getField", |this, call| {
        let field = this.field(&arr::text(&call.argument(0)))?;
        Ok(field.value())
    });
    on::<Content>("hasField", |this, call| {
        let name = arr::text(&call.argument(0));
        let has_field = if call.argument(1).is_truthy() {
            this.has_field_of_defined_type(&name)?
        } else {
            this.has_field(&name)?
        };
        Ok(Value::Bool(has_field))
    });
    on::<Content>("hasFieldDefined", |this, call| {
        this.has_field_defined(&arr::text(&call.argument(0)))
            .map(Value::Bool)
    });
    on::<Content>("addField", |this, call| {
        if let Some(field) = Field::of_value(&call.argument(0)) {
            this.add_field(&field)?;
        }
        Ok(this.value())
    });
    on::<Content>("removeField", |this, call| {
        if let Some(field) = Field::of_value(&call.argument(0)) {
            this.remove_field(&field)?;
        }
        Ok(this.value())
    });
}

fn register_links() {
    on::<Content>("getTaxonomies", |this, call| {
        let kind = optional(&call.argument(0));
        this.taxonomies_of(kind.as_deref())
    });
    on::<Content>("getTaxonomyValues", |this, _| {
        this.taxonomy_values().map(Value::Array)
    });
    on::<Content>("hasTaxonomyDefined", |this, call| {
        this.has_taxonomy_defined(&arr::text(&call.argument(0)))
            .map(Value::Bool)
    });
    change("addTaxonomy", Content::add_taxonomy);
    change("removeTaxonomy", Content::remove_taxonomy);
    for name in ["relationsFromThisContent", "relationsToThisContent"] {
        on::<Content>(&format!("get{}", ucfirst(name)), move |this, _| {
            this.read(name)
        });
    }
    change("addRelationsFromThisContent", Content::add_relation_from);
    change("addRelationsToThisContent", Content::add_relation_to);
    change(
        "removeRelationsFromThisContent",
        Content::remove_relation_from,
    );
    change("removeRelationsToThisContent", Content::remove_relation_to);
}

/// Registers a method that takes one entity and gives the record.
fn change<T: Entity + 'static>(name: &str, body: fn(&Content, &T) -> Outcome<()>) {
    on::<Content>(name, move |this, call| {
        if let Some(entity) = T::of_value(&call.argument(0)) {
            body(this, &entity)?;
        }
        Ok(this.value())
    });
}

/// The methods that the serializer reads last, in this order.
fn register_computed() {
    on::<Content>("getAuthorName", |this, _| match this.author()? {
        Some(author) => author.display_name().map(Value::from),
        None => Ok(Value::Null),
    });
    on::<Content>("getExtras", |this, _| {
        presentation::extras(this).map(Value::from)
    });
}
