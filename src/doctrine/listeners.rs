//! Port of `src/Event/Listener/*.php`: completes the entities that the ORM
//! reads or stores. The settings come from the current site. PHP has a
//! `RelationFillListener` too, but does not register it.

use std::any::Any;
use std::sync::Arc;

use php2rs_compatibility_tools::value::{Object, PhpArray, Value};
use php2rs_doctrine_event_manager::{
    EventArgs, EventListener, EventManagerInterface, ListenerError,
};
use php2rs_doctrine_orm::event::{LifecycleEventArgs, PreUpdateEventArgs};
use php2rs_doctrine_orm::events;
use twig::markup::Markup;

use crate::doctrine::Manager;
use crate::entity::content::Content;
use crate::entity::field::kind::Role;
use crate::entity::field::{Field, definition, trim_zero_width_whitespace};
use crate::entity::field_translation::FieldTranslation;
use crate::entity::taxonomy::Taxonomy;
use crate::entity::{Entity, Outcome, User, dates, status};
use crate::repository;
use crate::site::{self, Site};
use crate::support::arr;

/// Adds the listener to the events of an entity manager.
pub fn register(manager: &dyn EventManagerInterface) {
    let events = [events::POST_LOAD, events::PRE_PERSIST, events::PRE_UPDATE];
    manager.add_event_listener(&events, Arc::new(EntityListener));
}

struct EntityListener;

impl EventListener for EntityListener {
    fn call(&self, event_name: &str, event_args: &dyn EventArgs) -> Result<(), ListenerError> {
        let arguments: &dyn Any = event_args;
        if let Some(arguments) = arguments.downcast_ref::<PreUpdateEventArgs>() {
            before_update(arguments.get_object(), arguments.get_object_manager())?;
        } else if let Some(arguments) = arguments.downcast_ref::<LifecycleEventArgs>() {
            let (object, manager) = (arguments.get_object(), arguments.get_object_manager());
            if event_name == events::POST_LOAD {
                after_load(object, manager)?;
            } else {
                before_insert(object, manager)?;
            }
        }
        Ok(())
    }
}

fn after_load(object: &Object, manager: &Manager) -> Outcome<()> {
    let site = site::current()?;
    if let Some(content) = Content::of(object) {
        fill_loaded(&content, manager, &site)
    } else if let Some(field) = Field::of(object) {
        set_locales(&field, &site)
    } else if let Some(taxonomy) = Taxonomy::of(object) {
        taxonomy.set_definition_from(&site.section("taxonomies"))
    } else if let Some(user) = User::of(object) {
        fill_avatar(&user, &site)
    } else {
        Ok(())
    }
}

fn before_insert(object: &Object, manager: &Manager) -> Outcome<()> {
    if let Some(field) = Field::of(object) {
        return set_locales(&field, &*site::current()?);
    }
    let Some(content) = Content::of(object) else {
        return Ok(());
    };
    if content.author()?.is_none() {
        let author = repository::user::first_admin(manager)?;
        content.write(
            "author",
            author.map_or(Value::Null, |author| author.value()),
        )?;
    }
    if content.read("publishedAt")?.is_null() && content.status()? == status::PUBLISHED {
        content.set_date("publishedAt", &dates::now())?;
    }
    make_slug_unique(&content, manager)
}

fn before_update(object: &Object, manager: &Manager) -> Outcome<()> {
    if let Some(content) = Content::of(object) {
        return make_slug_unique(&content, manager);
    }
    let field = FieldTranslation::of(object).map(|translation| translation.field());
    if let Some(field) = field.transpose()?.flatten()
        && !field.is(Role::RawPersistable)
        && field.setting("sanitise")?.is_truthy()
    {
        let value = clean(&field.parsed_value()?, &*site::current()?);
        field.set_value(value.into())?;
    }
    Ok(())
}

/// `TranslatableListener::setLocales()`.
fn set_locales(field: &Field, site: &Site) -> Outcome<()> {
    if let Some(locale) = site.locale() {
        field.set_current_locale(locale)?;
    }
    field.set_default_locale(site.default_locale())
}

/// `ContentFillListener::postLoad()`.
pub(crate) fn fill_content(content: &Content, site: &Site) -> Outcome<()> {
    content.set_definition_from(&site.section("contenttypes"))
}

/// `postLoad()` of a record: also fills its fields.
fn fill_loaded(content: &Content, manager: &Manager, site: &Site) -> Outcome<()> {
    fill_content(content, site)?;
    let content_type = content.definition()?.unwrap_or_default();
    let falls_back = site
        .config()
        .is_on("general/localization/fallback_when_missing");
    for field in content.raw_fields()? {
        let name = field.name()?;
        let parents = parents_of(&field)?;
        let definition = definition::from_content_type(&name, &content_type, &parents);
        field.set_definition(&name, definition)?;
        field.set_default_locale(site.default_locale())?;
        field.set_uses_default_locale(falls_back)?;
        if field.is(Role::Parent) {
            fill_parent(&field, manager)?;
        }
    }
    Ok(())
}

/// The names of the fields around a field, the outer one first.
fn parents_of(field: &Field) -> Outcome<Vec<String>> {
    let mut names = Vec::new();
    let mut parent = field.parent()?;
    while let Some(field) = parent {
        names.push(field.name()?);
        parent = field.parent()?;
    }
    names.reverse();
    Ok(names)
}

/// `fillSet()` and `fillCollection()`: a collection has only the fields that
/// are in its definition.
fn fill_parent(field: &Field, manager: &Manager) -> Outcome<()> {
    let children = repository::field::children_of(manager, field)?;
    let defined = arr::isset(&field.definition()?, "fields").map_or_default(arr::cast);
    let is_set = field.kind().name() == "set";
    let mut kept = Vec::new();
    for child in children {
        if is_set || arr::isset(&defined, &child.name()?).is_some() {
            kept.push(child.value());
        }
    }
    field.set_value(PhpArray::list(kept).into())
}

/// `UserAvatarLoadListener::postLoad()`.
fn fill_avatar(user: &User, site: &Site) -> Outcome<()> {
    let default = site.config().text("general/user_avatar/default_avatar");
    if !user.read("avatar")?.is_truthy() && !default.is_empty() {
        user.write("avatar", default.as_str())?;
    }
    Ok(())
}

/// `ContentFillListener::guaranteeUniqueSlug()`: adds a number to the slug
/// until no other record of the content type has it.
fn make_slug_unique(content: &Content, manager: &Manager) -> Outcome<()> {
    let mut slug = content.slug(None)?.unwrap_or_default();
    if slug.is_empty() || slug == "0" {
        slug = next_slug(&next_slug(&content.content_type_singular_slug()?));
        content.set_field_value("slug", slug.as_str().into(), None)?;
    }
    while is_taken(content, &slug, manager)? {
        slug = next_slug(&slug);
        content.set_field_value("slug", slug.as_str().into(), None)?;
        slug = content.slug(None)?.unwrap_or_default();
    }
    Ok(())
}

fn is_taken(content: &Content, slug: &str, manager: &Manager) -> Outcome<bool> {
    let mut found = Vec::new();
    for field in repository::field::all_by_slug(manager, slug)? {
        for translation in field.translations()? {
            // PHP leaves the field at the last of its locales.
            field.set_locale(Some(&translation.locale()?))?;
            found.push((field.content()?, translation.locale()?));
        }
    }
    let own = content.find_field("slug")?;
    let own_locale = own.map(|field| field.current_locale()).transpose()?;
    let content_type = content.content_type_slug()?;
    for (other, locale) in found {
        let Some(other) = other else { continue };
        let is_other_locale = own_locale.as_ref().is_some_and(|own| *own != locale);
        if other.content_type_slug()? == content_type && !is_other_locale && !other.is_same(content)
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// `getSafeSlug()`: `page` becomes `page-1`, `page-1` becomes `page-2`.
fn next_slug(slug: &str) -> String {
    if let Some((start, number)) = slug.rsplit_once('-')
        && !number.is_empty()
        && number.bytes().all(|digit| digit.is_ascii_digit())
        && let Ok(number) = number.parse::<i64>()
    {
        return format!("{start}-{}", number.saturating_add(1));
    }
    format!("{slug}-1")
}

/// `FieldFillListener::clean()`.
fn clean(value: &Value, site: &Site) -> PhpArray {
    let clean = |text: &str| site.sanitise(&trim_zero_width_whitespace(text));
    let mut result = PhpArray::new();
    for (key, value) in &arr::cast(value) {
        let is_markup = value
            .as_object()
            .is_some_and(|object| object.downcast_ref::<Markup>().is_some());
        let cleaned = match value {
            Value::String(text) => clean(&text.to_string_lossy()).as_str().into(),
            value if is_markup => {
                let text = value.to_php_string_or_stringable().unwrap_or_default();
                Value::new_object(Markup::new(
                    clean(&text.to_string_lossy()).as_str(),
                    "UTF-8",
                ))
            }
            value => value.clone(),
        };
        result.insert(key.clone(), cleaned);
    }
    result
}
