//! The entities of Bolt, `src/Entity`. An entity is an object of the ORM; the
//! types of this module read and write it, and register the methods that
//! templates and forms call by their PHP names.

use std::sync::{Arc, Once};

use php2rs_compatibility_tools::value::{Object, Thrown, Value};
use php2rs_doctrine_orm::mapping;
use php2rs_doctrine_orm::object::{Call, EntityObject, method, register_method};
use symfony_doctrine_bridge::entity_classes;

mod account;
pub mod content;
pub(crate) mod dates;
pub mod declaration;
pub mod field;
pub mod field_translation;
mod list;
mod media;
pub mod relation;
pub mod status;
pub mod taxonomy;
mod user;

pub use account::{
    LOG, Log, RESET_PASSWORD_REQUEST, ResetPasswordRequest, USER_AUTH_TOKEN, UserAuthToken,
};
pub use content::Content;
pub use field::Field;
pub use media::Media;
pub use relation::Relation;
pub use taxonomy::Taxonomy;
pub use user::User;

/// What a method of an entity gives, or the PHP exception that it throws.
pub type Outcome<T> = Result<T, Thrown>;

/// A type that stands for the objects of one PHP class and its children.
pub trait Entity: Sized {
    /// The name of the PHP class.
    const CLASS: &'static str;

    /// The entity of an object that is of the class.
    fn from_object(object: Object) -> Self;

    /// The PHP object.
    fn object(&self) -> &Object;

    /// The entity of an object, `None` for an object of another class.
    fn of(object: &Object) -> Option<Self> {
        object
            .instance_of(Self::CLASS)
            .then(|| Self::from_object(Arc::clone(object)))
    }

    /// The entity of a value, `None` for a value that is not one.
    fn of_value(value: &Value) -> Option<Self> {
        value.as_object().and_then(Self::of)
    }

    /// The PHP value.
    fn value(&self) -> Value {
        Value::Object(Arc::clone(self.object()))
    }

    /// `$this->$name`, `null` for a property without a value.
    fn read(&self, name: &str) -> Outcome<Value> {
        let value = match self.object().downcast_ref::<EntityObject>() {
            Some(entity) => entity.read(name)?,
            None => None,
        };
        Ok(value.unwrap_or(Value::Null))
    }

    /// `$this->$name = $value`.
    fn write(&self, name: &str, value: impl Into<Value>) -> Outcome<()> {
        if let Some(entity) = self.object().downcast_ref::<EntityObject>() {
            entity.assign(name, value.into())?;
        }
        Ok(())
    }

    /// Whether both are the same PHP object.
    fn is_same(&self, other: &Self) -> bool {
        Arc::ptr_eq(self.object(), other.object())
    }
}

/// Makes the type `$name` for the entities of the PHP class `$class`.
#[macro_export]
macro_rules! entity {
    ($(#[$doc:meta])* $name:ident, $class:literal) => {
        $(#[$doc])*
        #[derive(Clone, Debug)]
        pub struct $name(php2rs_compatibility_tools::value::Object);

        impl $crate::entity::Entity for $name {
            const CLASS: &'static str = $class;

            fn from_object(object: php2rs_compatibility_tools::value::Object) -> Self {
                Self(object)
            }

            fn object(&self) -> &php2rs_compatibility_tools::value::Object {
                &self.0
            }
        }
    };
}
pub(crate) use entity;

/// Registers the body of the method `$name` of the class of `T`.
pub fn on<T: Entity>(
    name: &str,
    body: impl Fn(&T, Call<'_>) -> Outcome<Value> + Send + Sync + 'static,
) {
    on_class::<T>(T::CLASS, name, body);
}

/// The same for the class `class`, a child of the class of `T`.
pub fn on_class<T: Entity>(
    class: &str,
    name: &str,
    body: impl Fn(&T, Call<'_>) -> Outcome<Value> + Send + Sync + 'static,
) {
    let body = move |this: &Object, call: Call<'_>| body(&T::from_object(Arc::clone(this)), call);
    register_method(class, name, method(body));
}

/// Registers `get...()` and `set...()` for properties that have no other
/// rules, by the names of the properties.
pub fn accessors<T: Entity>(names: &[&'static str]) {
    for &name in names {
        let suffix = crate::support::str::ucfirst(name);
        on::<T>(&format!("get{suffix}"), move |this, _| this.read(name));
        on::<T>(&format!("set{suffix}"), move |this, call| {
            this.write(name, call.argument(0))?;
            Ok(this.value())
        });
    }
}

/// Declares the entities to the ORM. The types of fields of other packages
/// must be registered before, with [`field::kind::register`].
pub fn declare() {
    static DECLARED: Once = Once::new();
    DECLARED.call_once(|| {
        mapping::register_orm_classes();
        user::declare();
        account::declare();
        content::declare();
        field::declare();
        field_translation::declare();
        taxonomy::declare();
        relation::declare();
        media::declare();
        // The forms and the constraints read the class of a user.
        entity_classes::declare(User::CLASS);
    });
}

/// The classes of the entities, for the mapping.
pub fn classes() -> Vec<String> {
    let mut classes: Vec<String> = [
        User::CLASS,
        USER_AUTH_TOKEN,
        RESET_PASSWORD_REQUEST,
        LOG,
        Content::CLASS,
        Field::CLASS,
        field_translation::FieldTranslation::CLASS,
        Taxonomy::CLASS,
        Relation::CLASS,
        Media::CLASS,
    ]
    .map(str::to_owned)
    .to_vec();
    classes.extend(
        field::kind::all()
            .iter()
            .map(|kind| kind.class().to_owned()),
    );
    classes
}
