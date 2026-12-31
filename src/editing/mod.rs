//! What the editor does with a record: `contentFromPost()` of
//! `src/Controller/Backend/ContentEditController.php`, and the subscriber for
//! the events of a record.

use php2rs_compatibility_tools::php_array;
use php2rs_compatibility_tools::value::{PhpArray, Thrown, Value};
use php2rs_doctrine_orm::run_now::run_now;

mod collections;
mod links;
pub mod subscriber;

use crate::doctrine::Manager;
use crate::doctrine::listeners::fill_content;
use crate::entity::field::kind::Role;
use crate::entity::{Content, Entity, Field, Outcome, dates, status};
use crate::repository;
use crate::site::Site;
use crate::support::{arr, json};

/// Changes a record as a form asks.
pub struct Editor<'a> {
    /// The entity manager of the record.
    pub manager: &'a Manager,
    /// The site.
    pub site: &'a Site,
}

/// A date of the form, `null` when it is empty.
fn date(form: &PhpArray, name: &str) -> Outcome<Value> {
    if arr::is_empty(form, name) {
        return Ok(Value::Null);
    }
    dates::parse(&arr::text_of(form, name))
}

impl Editor<'_> {
    /// A new record of a content type, without values.
    pub fn new_record(&self, content_type: &str) -> Outcome<Content> {
        let content = Content::new()?;
        content.write("contentType", content_type)?;
        fill_content(&content, self.site)?;
        Ok(content)
    }

    /// `contentFromPost()`.
    pub fn apply(&self, content: &Content, form: &PhpArray) -> Outcome<()> {
        let locale = if arr::is_empty(form, "_edit_locale") {
            content.default_locale()?
        } else {
            arr::text_of(form, "_edit_locale")
        };
        fill_content(content, self.site)?;
        content.set_date("publishedAt", &date(form, "publishedAt")?)?;
        content.set_date("depublishedAt", &date(form, "depublishedAt")?)?;
        let new_status = json::find_scalar(arr::isset(form, "status").unwrap_or(&Value::Null));
        let new_status = arr::text(&new_status);
        if status::ALL.contains(&new_status.as_str()) {
            content.set_status(&new_status)?;
        }
        for (name, value) in &arr::part(form, "fields") {
            let field = self.field_to_update(content, &arr::key_text(name))?;
            self.update_field(&field, value, &locale)?;
        }
        for (name, value) in &arr::part(form, "sets") {
            let set = self.field_to_update(content, &arr::key_text(name))?;
            self.update_field(&set, value, &locale)?;
        }
        self.update_collections(content, form, &locale)?;
        let taxonomies = arr::part(form, "taxonomy");
        for (name, posted) in &taxonomies {
            let name = arr::key_text(name);
            if !name.contains("sortorder") {
                let order = arr::isset(&taxonomies, &format!("{name}-sortorder"));
                self.update_taxonomy(content, &name, posted, order)?;
            }
        }
        for (name, posted) in &arr::part(form, "relationship") {
            self.update_relations(content, &arr::key_text(name), posted)?;
        }
        Ok(())
    }

    /// `getFieldToUpdate()`: the field of the record, or a new one when there
    /// is none, or when it has another type than its definition.
    fn field_to_update(&self, content: &Content, name: &str) -> Outcome<Field> {
        let definition = content.field_definition(name)?.unwrap_or_default();
        if definition.is_empty() {
            let kind = arr::text(&content.read("contentType")?);
            let message = format!("Content type `{kind}` doesn't have field `{name}`.");
            return Err(Thrown::new("Exception", message, 0));
        }
        if let Some(field) = content.find_field(name)? {
            if content.has_field_of_defined_type(name)? {
                return Ok(field);
            }
            content.remove_field(&field)?;
            self.remove(&field)?;
            run_now(self.manager.flush())?;
        }
        let field = Field::from_definition(&definition, name, "")?;
        field.set_name(name)?;
        content.add_field(&field)?;
        Ok(field)
    }

    /// Removes an entity that the database has.
    fn remove(&self, entity: &impl Entity) -> Outcome<()> {
        if self.manager.contains(entity.object())? {
            run_now(self.manager.remove(entity.object()))?;
        }
        Ok(())
    }

    /// `updateField()`.
    fn update_field(&self, field: &Field, value: &Value, locale: &str) -> Outcome<()> {
        let is_localized = field.setting("localize")?.is_truthy();
        let own = self.site.default_locale();
        field.set_locale(Some(if is_localized { locale } else { own }))?;
        if field.kind().name() == "set" {
            self.update_set(field, value, locale)?;
        } else {
            let first = match value {
                Value::Array(items) => items.first().map(|(_, first)| first),
                _ => None,
            };
            let has_json = first.is_some_and(json::is_json);
            field.set_value(if has_json {
                json::find_array(value)?.into()
            } else {
                value.clone()
            })?;
        }
        if field.is(Role::MediaAware) {
            self.link_media(field)?;
        }
        Ok(())
    }

    fn update_set(&self, set: &Field, value: &Value, locale: &str) -> Outcome<()> {
        let definitions = arr::cast(&set.setting("fields")?);
        let mut children = Vec::new();
        for (name, value) in &arr::cast(value) {
            let held = set.values_for_editor()?;
            let Some(child) = held.get(name).and_then(Field::of_value) else {
                continue;
            };
            if child.is_new()? {
                child.set_parent(Some(set))?;
                if let Some(content) = set.content()? {
                    content.add_field(&child)?;
                }
            }
            let name = child.name()?;
            let definition = arr::isset(&definitions, &name).map_or_default(arr::cast);
            child.set_definition(&name, definition)?;
            self.update_field(&child, value, locale)?;
            children.push(child.value());
        }
        set.set_value(PhpArray::list(children).into())
    }

    /// `setLinkedMedia()` of an image.
    fn link_media(&self, field: &Field) -> Outcome<()> {
        let filename = field.get("filename")?;
        if !filename.is_truthy() {
            return Ok(());
        }
        let media = repository::media::by_filename(self.manager, &arr::text(&filename), "files")?;
        match media {
            Some(media) => field.set("media", media.read("id")?),
            None => Ok(()),
        }
    }
}

/// The facts of a record for the log.
fn log_context(content: &Content) -> Outcome<PhpArray> {
    let title = crate::presentation::extras(content)?;
    Ok(php_array![
        "content_id" => content.read("id")?,
        "content_type" => content.read("contentType")?,
        "title" => title.get_bytes(b"title").cloned().unwrap_or_default(),
    ])
}
