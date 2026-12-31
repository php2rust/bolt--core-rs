//! Declares a PHP class with its mapping: one call for each property.

use php2rs_compatibility_tools::value::Value;
use php2rs_doctrine_orm::mapping::attributes::{
    ClassAttributes, Column, Entity, GeneratedValue, Id, MappingAttribute, register_attributes,
};
use php2rs_doctrine_persistence::php_reflection::{
    ClassInfo, MethodInfo, PropertyInfo, Visibility, register_class,
};

/// A class of an entity that is not registered yet.
pub struct EntityClass {
    info: ClassInfo,
    attributes: ClassAttributes,
}

/// The PHP type of a property, and whether it can be `null`.
#[derive(Clone, Copy)]
pub enum Type {
    /// `string`, `int`, ...
    Of(&'static str),
    /// `?string`, `?int`, ...
    Nullable(&'static str),
}

impl EntityClass {
    /// `#[ORM\Entity] class $class`.
    pub fn new(class: &str) -> Self {
        Self {
            info: ClassInfo::class(class),
            attributes: ClassAttributes::new(class).class(Entity::default()),
        }
    }

    /// `extends $class`.
    #[must_use]
    pub fn extends(mut self, class: &str) -> Self {
        self.info = self.info.extends(class);
        self
    }

    /// `implements $interface`.
    #[must_use]
    pub fn implements(mut self, interface: &str) -> Self {
        self.info = self.info.implements(interface);
        self
    }

    /// Adds an attribute to the class.
    #[must_use]
    pub fn attribute(mut self, attribute: impl Into<MappingAttribute>) -> Self {
        self.attributes = self.attributes.class(attribute);
        self
    }

    /// The property `id` that the database counts.
    #[must_use]
    pub fn id(self, default: Value) -> Self {
        self.mapped(
            "id",
            Type::Nullable("int"),
            default,
            vec![
                Id::default().into(),
                GeneratedValue::default().into(),
                Column {
                    r#type: Some("integer".to_owned()),
                    ..Column::default()
                }
                .into(),
            ],
        )
    }

    /// A property that is not in the database.
    #[must_use]
    pub fn plain(self, name: &str, kind: Type, default: Value) -> Self {
        self.mapped(name, kind, default, Vec::new())
    }

    /// A property with a column of the Doctrine type `column_type`.
    #[must_use]
    pub fn column(self, name: &str, kind: Type, default: Value, column: Column) -> Self {
        self.mapped(name, kind, default, vec![column.into()])
    }

    /// The same for a public property.
    #[must_use]
    pub fn public_column(mut self, name: &str, column: Column) -> Self {
        let property = PropertyInfo::typed(name, "string", false).default_value("".into());
        self.info = self.info.property(property);
        self.attributes = self.attributes.property(name, vec![column.into()]);
        self
    }

    /// A property with these attributes.
    #[must_use]
    pub fn mapped(
        mut self,
        name: &str,
        kind: Type,
        default: Value,
        attributes: Vec<MappingAttribute>,
    ) -> Self {
        let (type_name, is_nullable) = match kind {
            Type::Of(name) => (name, false),
            Type::Nullable(name) => (name, true),
        };
        let property = PropertyInfo::typed(name, type_name, is_nullable)
            .default_value(default)
            .visibility(Visibility::Private);
        self.info = self.info.property(property);
        if !attributes.is_empty() {
            self.attributes = self.attributes.property(name, attributes);
        }
        self
    }

    /// Adds an attribute to a method: a callback of the ORM.
    #[must_use]
    pub fn callback(mut self, method: &str, attributes: Vec<MappingAttribute>) -> Self {
        self.info = self.info.method(MethodInfo::new(method));
        self.attributes = self.attributes.method(method, attributes);
        self
    }

    /// Registers the class.
    pub fn register(self) {
        register_class(self.info);
        register_attributes(self.attributes);
    }
}

/// `#[ORM\Column(type: $type)]`.
pub fn column(column_type: &str) -> Column {
    Column {
        r#type: Some(column_type.to_owned()),
        ..Column::default()
    }
}

/// `#[ORM\Column(type: 'string', length: $length)]`.
pub fn text(length: i64) -> Column {
    Column {
        length: Some(length),
        ..column("string")
    }
}

/// The same column that can be `NULL`.
pub fn nullable(column: Column) -> Column {
    Column {
        nullable: true,
        ..column
    }
}

/// A list of texts, for `cascade:`.
#[expect(
    clippy::unnecessary_wraps,
    reason = "the attributes have an optional list"
)]
pub fn cascade(names: &[&str]) -> Option<Vec<String>> {
    Some(names.iter().map(|name| (*name).to_owned()).collect())
}
