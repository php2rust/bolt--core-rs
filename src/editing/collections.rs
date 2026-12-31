//! The collections of a record: `updateCollections()` of
//! `src/Controller/Backend/ContentEditController.php`, and
//! `src/Utils/TranslationsManager.php`.

use std::collections::{BTreeMap, HashMap};

use php2rs_compatibility_tools::value::numeric::is_numeric;
use php2rs_compatibility_tools::value::{Key, PhpArray, Thrown, Value, ops};

use crate::editing::Editor;
use crate::entity::field::kind::Role;
use crate::entity::field_translation::FieldTranslation;
use crate::entity::{Content, Entity, Field, Outcome};
use crate::support::arr;

/// The fields in a field.
fn children(field: &Field) -> Outcome<Vec<Field>> {
    let values = field.values()?;
    Ok(values.values().filter_map(Field::of_value).collect())
}

/// `TranslationsManager`: gives the fields that the form makes again the
/// texts that the old ones have in the other languages.
struct Translations {
    /// The translations by the id of the field.
    held: HashMap<i64, Vec<FieldTranslation>>,
    /// `keys-collections`: the id of the old field by the place of the new
    /// one.
    keys: PhpArray,
}

impl Translations {
    fn new(collections: &[Field], keys: PhpArray) -> Outcome<Self> {
        let mut held = HashMap::new();
        for collection in collections {
            Self::collect(collection, &mut held)?;
        }
        Ok(Self { held, keys })
    }

    fn collect(field: &Field, held: &mut HashMap<i64, Vec<FieldTranslation>>) -> Outcome<()> {
        for child in children(field)? {
            if child.is(Role::Parent) {
                Self::collect(&child, held)?;
            }
            held.insert(ops::to_int(&child.id()?), child.translations()?);
        }
        Ok(())
    }

    /// The id of the old field, `None` when the form has none.
    fn old_id(&self, field: &Field, collection: &str, order: &Key) -> Outcome<Option<i64>> {
        let parent = field.parent()?.map(|parent| parent.name()).transpose()?;
        let name = Key::from(field.name()?.as_str());
        let place = match parent.filter(|parent| parent != collection) {
            Some(parent) => vec![parent.as_str().into(), order.clone(), name],
            None => vec![name, order.clone()],
        };
        let mut value = arr::isset(&self.keys, collection).cloned();
        for key in place {
            value = match value {
                Some(Value::Array(items)) => items.get(&key).cloned(),
                _ => None,
            };
        }
        let id = value.map_or_default(|value| arr::text(&value));
        Ok(is_numeric(id.as_bytes()).then(|| ops::to_int(&id.into())))
    }

    /// `applyTranslations()`: not the one that the form has.
    fn apply(&self, field: &Field, collection: &str, order: &Key) -> Outcome<()> {
        if field.is(Role::Parent) {
            for child in children(field)? {
                self.apply(&child, collection, order)?;
            }
            return Ok(());
        }
        let id = self.old_id(field, collection, order)?;
        let own = field.current_locale()?;
        for translation in id.and_then(|id| self.held.get(&id)).into_iter().flatten() {
            if translation.locale()? != own {
                field.add_translation(translation)?;
            }
        }
        Ok(())
    }
}

impl Editor<'_> {
    /// `removeFieldChildren()`.
    fn remove_children(&self, content: &Content, field: &Field) -> Outcome<()> {
        for child in children(field)? {
            if child.is(Role::Parent) {
                self.remove_children(content, &child)?;
            }
            content.remove_field(&child)?;
            self.remove(&child)?;
        }
        Ok(())
    }

    /// `updateCollections()`: makes all fields in the collections again.
    pub(super) fn update_collections(
        &self,
        content: &Content,
        form: &PhpArray,
        locale: &str,
    ) -> Outcome<()> {
        let mut collections = content.fields()?;
        collections.retain(|field| field.kind().name() == "collection");
        let translations = Translations::new(&collections, arr::part(form, "keys-collections"))?;
        for collection in &collections {
            self.remove_children(content, collection)?;
        }
        for (name, items) in &arr::part(form, "collections") {
            let name = arr::key_text(name);
            let collection = self.field_to_update(content, &name)?;
            let items = arr::cast(items);
            let definitions = arr::cast(&collection.setting("fields")?);
            let mut fields = BTreeMap::new();
            for (kind, instances) in &items {
                let kind = arr::key_text(kind);
                // This entry only has the order of the others.
                if kind == "order" {
                    continue;
                }
                for (id, value) in &arr::cast(instances) {
                    let order = position(&items, id)?;
                    let definition = arr::isset(&definitions, &kind).map_or_default(arr::cast);
                    let field = Field::from_definition(&definition, &kind, "")?;
                    field.set_parent(Some(&collection))?;
                    field.write("sortorder", order)?;
                    content.add_field(&field)?;
                    self.update_field(&field, value, locale)?;
                    translations.apply(&field, &name, id)?;
                    fields.insert(order, field.value());
                }
            }
            let fields: PhpArray = fields.into_iter().collect();
            collection.set_value(fields.into())?;
        }
        Ok(())
    }
}

/// The place of a field in the entry `order` of a collection.
fn position(items: &PhpArray, id: &Key) -> Outcome<i64> {
    let id = arr::key_text(id);
    let order = arr::part(items, "order");
    let found = order
        .iter()
        .filter(|(_, held)| arr::text(held) == id)
        .last();
    let message = format!("There is no order for the field `{id}` of the collection.");
    found
        .map(|(place, _)| ops::to_int(&arr::key_text(place).into()))
        .ok_or_else(|| Thrown::new("Exception", message, 0))
}
