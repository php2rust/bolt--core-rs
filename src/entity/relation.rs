//! Port of `src/Entity/Relation.php`: a link from one record to another.

use php2rs_compatibility_tools::value::{PhpArray, Value};
use php2rs_doctrine_orm::mapping::attributes::{
    JoinColumn, JoinColumnProperties, ManyToOne, MappingAttribute,
};
use php2rs_doctrine_orm::object::construct;

use crate::entity::content::Content;
use crate::entity::declaration::{EntityClass, Type, column};
use crate::entity::{Entity, Outcome, accessors, entity, on};
use crate::error::FieldError;
use crate::support::arr;
use crate::support::collection::unwrap;

entity! {
    /// A link from one record to another.
    Relation, "Bolt\\Entity\\Relation"
}

impl Relation {
    /// `new Relation($from, $to)`.
    pub fn new(from: &Content, to: &Content) -> Outcome<Self> {
        construct(Self::CLASS, &[from.value(), to.value()]).map(Self::from_object)
    }

    /// `getFromContent()`.
    pub fn source(&self) -> Outcome<Option<Content>> {
        self.read("fromContent")
            .map(|content| Content::of_value(&content))
    }

    /// `getToContent()`.
    pub fn target(&self) -> Outcome<Option<Content>> {
        self.read("toContent")
            .map(|content| Content::of_value(&content))
    }

    /// `getDefinition()`.
    pub fn definition(&self) -> Outcome<PhpArray> {
        let held = arr::cast(&unwrap(&self.read("definition")?));
        if !held.is_empty() || self.source()?.is_none() {
            return Ok(held);
        }
        self.set_definition()?;
        Ok(arr::cast(&unwrap(&self.read("definition")?)))
    }

    /// `setDefinitionFromContentDefinition()`.
    pub fn set_definition(&self) -> Outcome<()> {
        let (Some(from), Some(to)) = (self.source()?, self.target()?) else {
            return Err(FieldError::NoOwner.into());
        };
        let definition = from.definition()?.ok_or(FieldError::NoOwner)?;
        let relations = arr::isset(&definition, "relations").map_or_default(arr::cast);
        let relation =
            arr::isset(&relations, &to.content_type_slug()?).ok_or(FieldError::UnknownRelation)?;
        self.write("definition", relation.clone())
    }
}

/// `#[ORM\ManyToOne(targetEntity: Content::class, inversedBy: $inverse)]`.
fn content(inverse: &str) -> Vec<MappingAttribute> {
    vec![
        ManyToOne {
            target_entity: Some(Content::CLASS.to_owned()),
            fetch: "EAGER".to_owned(),
            inversed_by: Some(inverse.to_owned()),
            ..ManyToOne::default()
        }
        .into(),
        JoinColumn(JoinColumnProperties {
            nullable: Some(false),
            on_delete: "CASCADE".into(),
            ..JoinColumnProperties::default()
        })
        .into(),
    ]
}

pub(super) fn declare() {
    let record = Type::Nullable(Content::CLASS);
    EntityClass::new(Relation::CLASS)
        .id(Value::Null)
        .mapped(
            "fromContent",
            record,
            Value::Null,
            content("relationsFromThisContent"),
        )
        .mapped(
            "toContent",
            record,
            Value::Null,
            content("relationsToThisContent"),
        )
        .column("position", Type::Of("int"), 0.into(), column("integer"))
        .plain("definition", Type::Of("mixed"), PhpArray::new().into())
        .register();
    accessors::<Relation>(&["position", "fromContent", "toContent"]);
    on::<Relation>("__construct", |this, call| {
        this.write("fromContent", call.argument(0))?;
        this.write("toContent", call.argument(1))?;
        this.set_definition()?;
        if let (Some(from), Some(to)) = (this.source()?, this.target()?) {
            from.add_relation_from(this)?;
            to.add_relation_to(this)?;
        }
        Ok(Value::Null)
    });
    on::<Relation>("getId", |this, _| this.read("id"));
    on::<Relation>("getDefinition", |this, _| {
        this.definition()
            .map(|definition| crate::support::collection::wrap(definition.into()))
    });
}
