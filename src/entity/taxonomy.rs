//! Port of `src/Entity/Taxonomy.php`: a word that records have in common.

use php2rs_compatibility_tools::value::{PhpArray, Value};
use php2rs_doctrine_orm::mapping::attributes::ManyToMany;
use php2rs_doctrine_orm::object::construct;

use crate::configuration::content;
use crate::entity::content::Content;
use crate::entity::declaration::{EntityClass, Type, column, text};
use crate::entity::{Entity, Outcome, accessors, entity, list, on};
use crate::support::collection::{Collection, TAXONOMY_TYPE};
use crate::support::{arr, str};

entity! {
    /// A word that records have in common.
    Taxonomy, "Bolt\\Entity\\Taxonomy"
}

impl Taxonomy {
    /// `new Taxonomy()`.
    pub fn new() -> Outcome<Self> {
        construct(Self::CLASS, &[]).map(Self::from_object)
    }

    /// `getType()`: the slug of the taxonomy.
    pub fn kind(&self) -> Outcome<String> {
        self.read("type").map(|value| arr::text(&value))
    }

    /// `getSlug()`.
    pub fn slug(&self) -> Outcome<String> {
        self.read("slug").map(|value| arr::text(&value))
    }

    /// `getName()`.
    pub fn name(&self) -> Outcome<String> {
        self.read("name").map(|value| arr::text(&value))
    }

    /// `setSlug()`.
    pub fn set_slug(&self, slug: &str) -> Outcome<()> {
        self.write("slug", str::slug(slug))
    }

    /// `getDefinition()`.
    pub fn definition(&self) -> Outcome<Option<PhpArray>> {
        let held = self.read("taxonomyTypeDefinition")?;
        let definition = held.as_object().and_then(Collection::of);
        Ok(definition.map(Collection::items))
    }

    /// `setDefinitionFromTaxonomyTypesConfig()`.
    pub fn set_definition_from(&self, types: &PhpArray) -> Outcome<()> {
        let definition = content::taxonomy_type(&self.kind()?, types);
        self.write(
            "taxonomyTypeDefinition",
            Collection::value(TAXONOMY_TYPE, definition),
        )
    }

    /// A slug of the taxonomy; its type when there is no definition.
    fn type_slug(&self, name: &str) -> Outcome<String> {
        self.definition()?.map_or_else(
            || self.kind(),
            |definition| Ok(arr::text_of(&definition, name)),
        )
    }

    /// `getTaxonomyTypeSlug()`.
    pub fn taxonomy_slug(&self) -> Outcome<String> {
        self.type_slug("slug")
    }

    /// `getTaxonomyTypeSingularSlug()`.
    pub fn taxonomy_singular_slug(&self) -> Outcome<String> {
        self.type_slug("singular_slug")
    }

    /// `addContent()`.
    pub fn add_content(&self, content: &Content) -> Outcome<()> {
        list::add_new(&self.read("content")?, content).map(drop)
    }

    /// `removeContent()`.
    pub fn remove_content(&self, content: &Content) -> Outcome<()> {
        list::remove(&self.read("content")?, content).map(drop)
    }
}

pub(super) fn declare() {
    let string = Type::Of("string");
    EntityClass::new(Taxonomy::CLASS)
        .id(Value::Null)
        .mapped(
            "content",
            Type::Of("Doctrine\\Common\\Collections\\Collection"),
            Value::Null,
            vec![
                ManyToMany {
                    inversed_by: Some("taxonomies".to_owned()),
                    ..ManyToMany::new(Content::CLASS)
                }
                .into(),
            ],
        )
        .column("type", string, "".into(), text(191))
        .column("slug", string, "".into(), text(191))
        .column("name", string, "".into(), text(191))
        .column("sortorder", Type::Of("int"), 0.into(), column("integer"))
        .plain(
            "taxonomyTypeDefinition",
            Type::Nullable("object"),
            Value::Null,
        )
        .register();
    accessors::<Taxonomy>(&["type", "slug", "name", "sortorder"]);
    on::<Taxonomy>("__construct", |this, _| {
        this.write("content", list::empty())?;
        Ok(Value::Null)
    });
    on::<Taxonomy>("getId", |this, _| this.read("id"));
    on::<Taxonomy>("getContent", |this, _| this.read("content"));
    on::<Taxonomy>("getDefinition", |this, _| {
        this.read("taxonomyTypeDefinition")
    });
    on::<Taxonomy>("setSlug", |this, call| {
        this.set_slug(&arr::text(&call.argument(0)))?;
        Ok(this.value())
    });
    on::<Taxonomy>("getTaxonomyTypeSlug", |this, _| {
        this.taxonomy_slug().map(Value::from)
    });
    on::<Taxonomy>("getTaxonomyTypeSingularSlug", |this, _| {
        this.taxonomy_singular_slug().map(Value::from)
    });
    on::<Taxonomy>("addContent", |this, call| {
        if let Some(content) = Content::of_value(&call.argument(0)) {
            this.add_content(&content)?;
        }
        Ok(this.value())
    });
    on::<Taxonomy>("removeContent", |this, call| {
        if let Some(content) = Content::of_value(&call.argument(0)) {
            this.remove_content(&content)?;
        }
        Ok(this.value())
    });
}
