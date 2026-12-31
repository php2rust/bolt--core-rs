//! Port of `src/Entity/FieldTranslation.php` and of `BoltTranslationTrait`:
//! the value of a field in one locale.

use php2rs_compatibility_tools::value::{PhpArray, Value};
use php2rs_doctrine_orm::mapping::attributes::{
    Column, JoinColumn, JoinColumnProperties, ManyToOne, UniqueConstraint,
};
use php2rs_doctrine_orm::object::construct;

use crate::entity::declaration::{EntityClass, Type, cascade, column, text};
use crate::entity::field::Field;
use crate::entity::{Entity, Outcome, accessors, entity, on};
use crate::support::arr;
use crate::support::collection::unwrap;

entity! {
    /// The value of a field in one locale.
    FieldTranslation, "Bolt\\Entity\\FieldTranslation"
}

impl FieldTranslation {
    /// A translation without a value.
    pub fn new(locale: &str) -> Outcome<Self> {
        let translation = construct(Self::CLASS, &[]).map(Self::from_object)?;
        translation.write("locale", locale)?;
        Ok(translation)
    }

    /// `getLocale()`.
    pub fn locale(&self) -> Outcome<String> {
        self.read("locale").map(|locale| arr::text(&locale))
    }

    /// `getValue()`.
    pub fn values(&self) -> Outcome<PhpArray> {
        self.read("value").map(|value| arr::cast(&value))
    }

    /// `setValue()`.
    pub fn set_value(&self, value: &Value) -> Outcome<()> {
        self.write("value", arr::cast(&unwrap(value)))
    }

    /// `isEmpty()`.
    pub fn is_empty(&self) -> Outcome<bool> {
        self.values().map(|values| values.is_empty())
    }

    /// `getTranslatable()`.
    pub fn field(&self) -> Outcome<Option<Field>> {
        self.read("translatable")
            .map(|field| Field::of_value(&field))
    }

    /// `setTranslatable()`.
    pub fn set_translatable(&self, field: &Field) -> Outcome<()> {
        self.write("translatable", field.value())
    }
}

pub(super) fn declare() {
    let mut options = PhpArray::new();
    options.insert("jsonb", Value::Bool(true));
    EntityClass::new(FieldTranslation::CLASS)
        .attribute(UniqueConstraint {
            name: Some("field_translation_unique_translation".to_owned()),
            columns: Some(vec!["translatable_id".to_owned(), "locale".to_owned()]),
            ..UniqueConstraint::default()
        })
        .id(Value::Null)
        .mapped(
            "value",
            Type::Of("mixed"),
            PhpArray::new().into(),
            vec![
                Column {
                    options,
                    ..column("json")
                }
                .into(),
            ],
        )
        .column("locale", Type::Of("string"), "".into(), text(5))
        .mapped(
            "translatable",
            Type::Nullable(Field::CLASS),
            Value::Null,
            vec![
                ManyToOne {
                    target_entity: Some(Field::CLASS.to_owned()),
                    inversed_by: Some("translations".to_owned()),
                    cascade: cascade(&["persist"]),
                    ..ManyToOne::default()
                }
                .into(),
                JoinColumn(JoinColumnProperties {
                    on_delete: "CASCADE".into(),
                    ..JoinColumnProperties::named("translatable_id", "id")
                })
                .into(),
            ],
        )
        .register();
    accessors::<FieldTranslation>(&["locale", "translatable"]);
    on::<FieldTranslation>("getId", |this, _| this.read("id"));
    on::<FieldTranslation>("getValue", |this, _| this.values().map(Value::Array));
    on::<FieldTranslation>("isEmpty", |this, _| this.is_empty().map(Value::Bool));
    on::<FieldTranslation>("setValue", |this, call| {
        this.set_value(&call.argument(0))?;
        Ok(this.value())
    });
    on::<FieldTranslation>("get", |this, call| {
        let values = this.values()?;
        let key = arr::text(&call.argument(0));
        Ok(arr::isset(&values, &key).cloned().unwrap_or_default())
    });
}
