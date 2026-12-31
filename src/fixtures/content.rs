//! Port of `src/DataFixtures/ContentFixtures.php`: records of all content
//! types.

use std::cell::RefCell;
use std::path::Path;

use doctrine_fixtures::{Fixture, Manager, References};
use php2rs_compatibility_tools::value::{PhpArray, Value};
use php2rs_doctrine_orm::run_now::run_now;
use symfony_finder::SplFileInfo;

use crate::entity::field::kinds::select;
use crate::entity::{Content, Entity, Field, Outcome, User, dates, status};
use crate::fixtures::{
    CONTENT, GROUPS, TAXONOMIES, USERS, array_rand, presets, random_records, values,
};
use crate::support::arr;
use crate::{repository, site};

/// The states of a record that has no given one.
const STATUSES: [&str; 6] = [
    status::PUBLISHED,
    status::PUBLISHED,
    status::PUBLISHED,
    status::HELD,
    status::DRAFT,
    status::TIMED,
];

pub(super) struct ContentFixtures {
    append: bool,
    presets: RefCell<PhpArray>,
}

/// What all fields of a record need.
struct Record<'a> {
    content: Content,
    content_type: &'a PhpArray,
    preset: PhpArray,
    images: &'a [SplFileInfo],
    default_locale: String,
}

/// Whether a field is a part of another one.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    Content,
    Parent,
}

impl ContentFixtures {
    /// Starts the random numbers with `general/fixtures_seed`.
    pub(super) fn new(public_folder: &Path, append: bool) -> Outcome<Self> {
        let site = site::current()?;
        let seed = site.config().get("general/fixtures_seed");
        if let Some(seed) = seed.filter(Value::is_truthy) {
            faker::seed(arr::text(&seed).parse().unwrap_or_default());
        }
        Ok(Self {
            append,
            presets: RefCell::new(presets::read(public_folder)?),
        })
    }

    /// `getPreset()`: the next given record of a content type.
    fn next_preset(&self, slug: &str) -> PhpArray {
        if self.append {
            return PhpArray::new();
        }
        let mut presets = self.presets.borrow_mut();
        let mut of_type = arr::part(&presets, slug)
            .values()
            .cloned()
            .collect::<Vec<_>>();
        if of_type.is_empty() {
            return PhpArray::new();
        }
        let preset = arr::cast(&of_type.remove(0));
        presets.insert(slug, PhpArray::list(of_type).into());
        preset
    }

    fn load_type(
        &self,
        (manager, references): (&Manager, &References),
        content_type: &PhpArray,
        images: &[SplFileInfo],
    ) -> Outcome<()> {
        let is_singleton = !arr::is_empty(content_type, "singleton");
        // Only add singletons on the first run.
        if self.append && is_singleton {
            return Ok(());
        }
        let records = arr::isset(content_type, "listing_records").map_or(0, |records| {
            php2rs_compatibility_tools::value::ops::to_int(records)
        });
        let amount = if is_singleton { 1 } else { records * 3 };
        let slug = arr::text_of(content_type, "slug");
        for number in 1..=amount {
            let author: User = if number == 1 {
                random_records::named(references, "user_admin")?
            } else {
                random_records::entity(references, "")?
            };
            let content = Content::new()?;
            content.set_definition(content_type.clone())?;
            content.write("contentType", slug.as_str())?;
            content.write("author", author.value())?;
            for name in ["createdAt", "modifiedAt", "publishedAt"] {
                let time = faker::date_time_between("-1 year", "now");
                content.set_date(name, &dates::parse(&format!("@{time}"))?)?;
            }
            let preset = self.next_preset(&slug);
            let status = if number == 1 || !preset.is_empty() {
                let given = arr::isset(&preset, "status").map(arr::text);
                given.unwrap_or_else(|| status::PUBLISHED.to_owned())
            } else {
                let chosen = array_rand::one(&[0, 1, 2, 3, 4, 5]).unwrap_or_default();
                STATUSES[chosen].to_owned()
            };
            content.set_status(&status)?;
            let record = Record {
                content,
                content_type,
                preset,
                images,
                default_locale: site::current()?.default_locale().to_owned(),
            };
            record.load_fields()?;
            record.load_taxonomies(references)?;
            let name = record.content.slug(None)?.unwrap_or_default();
            let object = record.content.object();
            references.set(&format!("content_{slug}_{name}"), object)?;
            manager.persist(object)?;
        }
        Ok(())
    }

    /// `setSelectFieldsMappedWithContent()`: a select with records gets one of
    /// them, now that they have their numbers.
    fn select_records(manager: &Manager, references: &References) -> Outcome<()> {
        let default_locale = site::current()?.default_locale().to_owned();
        for content in repository::content::everything(manager)? {
            let locales = content.content_type_locales()?;
            for field in content.fields()? {
                let Some(content_type) = select::selected_type(&field)? else {
                    continue;
                };
                let prefix = format!("content_{content_type}");
                let Ok(chosen) = random_records::entity::<Content>(references, &prefix) else {
                    continue;
                };
                let name = field.name()?;
                let value: Value = PhpArray::list([chosen.read("id")?]).into();
                content.set_field_value(&name, value.clone(), Some(&default_locale))?;
                for locale in other_locales(&locales, &content.default_locale()?) {
                    content.set_field_value(&name, value.clone(), Some(locale))?;
                }
            }
            manager.persist(content.object())?;
        }
        run_now(manager.flush())
    }
}

/// The locales that get a value: not the default one, and not the last one,
/// which stays empty for tests.
fn other_locales<'a>(locales: &'a [String], default: &str) -> impl Iterator<Item = &'a String> {
    let last = locales.len().saturating_sub(1);
    let locales = locales[..last].iter();
    locales.filter(move |locale| *locale != default)
}

impl Record<'_> {
    /// All fields, and the slugs last, because they use the others.
    fn load_fields(&self) -> Outcome<()> {
        let fields = arr::part(self.content_type, "fields");
        for is_slug in [false, true] {
            for (name, definition) in &fields {
                let definition = arr::cast(definition);
                if (arr::text_of(&definition, "type") == "slug") == is_slug {
                    self.load_field(&arr::key_text(name), &definition, Place::Content)?;
                }
            }
        }
        Ok(())
    }

    fn value(&self, name: &str, definition: &PhpArray) -> Outcome<Value> {
        if let Some(value) = arr::isset(&self.preset, name) {
            return Ok(value.clone());
        }
        values::of_type(definition, &self.content, self.images).map(Value::from)
    }

    /// `loadField()`.
    fn load_field(&self, name: &str, definition: &PhpArray, place: Place) -> Outcome<Field> {
        let field = Field::from_definition(definition, name, "")?;
        field.set_locale(Some(&self.default_locale))?;
        let has_preset = arr::isset(&self.preset, name).is_some();
        match arr::text_of(definition, "type").as_str() {
            "collection" if !has_preset => self.load_collection(&field)?,
            "set" if !has_preset => {
                let children = self.children(&field)?;
                let children = children.iter().map(Entity::value);
                field.set_value(PhpArray::list(children).into())?;
            }
            _ => field.set_value(self.value(name, definition)?)?,
        }
        field.write("sortorder", 5)?;
        if place == Place::Content {
            self.content.add_field(&field)?;
        }
        if !arr::is_empty(definition, "localize") {
            let locales = arr::part(self.content_type, "locales");
            let locales: Vec<String> = locales.values().map(arr::text).collect();
            for locale in other_locales(&locales, &self.default_locale) {
                let value = self.value(name, definition)?;
                field.translate(locale, false)?.set_value(&value)?;
            }
            field.merge_new_translations()?;
        }
        Ok(field)
    }

    /// The fields in a set or a collection.
    fn children(&self, field: &Field) -> Outcome<Vec<Field>> {
        let children = arr::part(&field.definition()?, "fields");
        let children = children.iter();
        children
            .map(|(name, definition)| {
                self.load_field(&arr::key_text(name), &arr::cast(definition), Place::Parent)
            })
            .collect()
    }

    /// `loadCollectionField()`.
    fn load_collection(&self, field: &Field) -> Outcome<()> {
        let children = arr::part(&field.definition()?, "fields");
        for (order, (name, definition)) in (0_i64..).zip(&children) {
            let (name, definition) = (arr::key_text(name), arr::cast(definition));
            let child = self.load_field(&name, &definition, Place::Parent)?;
            child.set_parent(Some(field))?;
            child.write("sortorder", order)?;
            self.content.add_field(&child)?;
        }
        Ok(())
    }

    fn load_taxonomies(&self, references: &References) -> Outcome<()> {
        for kind in arr::part(self.content_type, "taxonomy").values() {
            let kind = arr::text(kind);
            let amount = match kind.as_str() {
                "categories" => {
                    if let Some(given) = arr::isset(&self.preset, "taxonomy:categories") {
                        for name in arr::cast(given).values().map(arr::text) {
                            let name = format!("taxonomy_categories_{name}");
                            let taxonomy = random_records::named(references, &name)?;
                            self.content.add_taxonomy(&taxonomy)?;
                        }
                        continue;
                    }
                    2
                }
                "tags" => 4,
                _ => 1,
            };
            for taxonomy in random_records::taxonomies(references, &kind, amount)? {
                self.content.add_taxonomy(&taxonomy)?;
            }
        }
        Ok(())
    }
}

impl Fixture for ContentFixtures {
    fn class(&self) -> &str {
        CONTENT
    }

    fn groups(&self) -> &[&str] {
        &GROUPS
    }

    fn dependencies(&self) -> &[&str] {
        &[USERS, TAXONOMIES]
    }

    fn load(&self, manager: &Manager, references: &References) -> Outcome<()> {
        let site = site::current()?;
        let folder = site.config().paths().resolve("files")?;
        let images = random_records::images(&folder)?;
        for content_type in site.section("contenttypes").values() {
            let content_type = arr::cast(content_type);
            self.load_type((manager, references), &content_type, &images)?;
        }
        run_now(manager.flush())?;
        Self::select_records(manager, references)
    }
}
