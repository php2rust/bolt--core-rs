//! Port of `src/Collection/DeepCollection.php`, on the part of
//! `Illuminate\Support\Collection` that Bolt and its templates use: a PHP
//! array as an object. An array in it is a collection too.

use std::sync::{Arc, PoisonError, RwLock};

use php2rs_compatibility_tools::value::compare::loose_equals;
use php2rs_compatibility_tools::value::iteration::{PairsIterator, PhpIterator};
use php2rs_compatibility_tools::value::{
    Key, Object, PhpArray, PhpObject, PhpString, Thrown, Value, ops,
};

/// The class of the parts of the configuration.
pub const DEEP_COLLECTION: &str = "Bolt\\Collection\\DeepCollection";
/// The class of the collections that are not a part of the configuration.
pub const COLLECTION: &str = "Illuminate\\Support\\Collection";
/// The definition of a content type.
pub const CONTENT_TYPE: &str = "Bolt\\Configuration\\Content\\ContentType";
/// The definition of a field.
pub const FIELD_TYPE: &str = "Bolt\\Configuration\\Content\\FieldType";
/// The definition of a taxonomy.
pub const TAXONOMY_TYPE: &str = "Bolt\\Configuration\\Content\\TaxonomyType";

/// A PHP array as an object of the class `class`.
#[derive(Debug)]
pub struct Collection {
    class: &'static str,
    items: RwLock<PhpArray>,
}

impl Collection {
    /// `new $class($items)`.
    pub const fn new(class: &'static str, items: PhpArray) -> Self {
        Self {
            class,
            items: RwLock::new(items),
        }
    }

    /// The same as a PHP value.
    pub fn value(class: &'static str, items: PhpArray) -> Value {
        Value::new_object(Self::new(class, items))
    }

    /// The collection behind a PHP object.
    pub fn of(object: &Object) -> Option<&Self> {
        object.downcast_ref::<Self>()
    }

    /// `all()`: the items. The arrays in them are plain arrays.
    pub fn items(&self) -> PhpArray {
        self.items
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// `put()`.
    pub fn put(&self, key: impl Into<Key>, value: Value) {
        self.items
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key, value);
    }

    /// `get()`: `null` when there is no item with this key.
    pub fn get(&self, key: &str) -> Value {
        let items = self.items.read().unwrap_or_else(PoisonError::into_inner);
        items
            .get_bytes(key.as_bytes())
            .map_or(Value::Null, |value| wrap(value.clone()))
    }

    fn has_magic_call(&self) -> bool {
        matches!(self.class, CONTENT_TYPE | TAXONOMY_TYPE)
    }

    fn call(&self, name: &str, arguments: &[Value]) -> Option<Value> {
        let items = self.items();
        let argument = |index: usize| arguments.get(index).cloned().unwrap_or(Value::Null);
        let edge = |entry: Option<(&Key, &Value)>| {
            entry.map_or(Value::Null, |(_, value)| wrap(value.clone()))
        };
        let new = |items| Self::value(COLLECTION, items);
        Some(match name.to_ascii_lowercase().as_str() {
            "get" => match Key::from_value(&argument(0)).and_then(|key| items.get(&key).cloned()) {
                Some(value) => wrap(value),
                None => argument(1),
            },
            "has" => {
                let key = Key::from_value(&argument(0));
                Value::Bool(key.is_some_and(|key| items.contains_key(&key)))
            }
            "all" => Value::Array(items.iter().fold(PhpArray::new(), |mut all, (key, value)| {
                all.insert(key.clone(), wrap(value.clone()));
                all
            })),
            "toarray" => Value::Array(items),
            "keys" => new(PhpArray::list(items.keys().map(Key::to_value))),
            "values" => new(PhpArray::list(items.values().cloned())),
            "first" => edge(items.first()),
            "last" => edge(items.last()),
            "isempty" => Value::Bool(items.is_empty()),
            "isnotempty" => Value::Bool(!items.is_empty()),
            "count" => count(&items),
            "contains" => {
                let needle = argument(0);
                Value::Bool(items.values().any(|item| loose_equals(item, &needle)))
            }
            "slice" => {
                let length = argument(1);
                let length = (!length.is_null()).then(|| ops::to_int(&length));
                new(items.slice(ops::to_int(&argument(0)), length, true))
            }
            "implode" => {
                let glue = argument(0).to_php_string().unwrap_or_default();
                super::arr::implode(&glue.to_string_lossy(), &items).into()
            }
            "put" => {
                if let Some(key) = Key::from_value(&argument(0)) {
                    self.put(key, argument(1));
                }
                Value::Null
            }
            "getslug" if self.has_magic_call() => self.get("slug"),
            _ if self.has_magic_call() => self.get(name),
            _ => return None,
        })
    }
}

fn count(items: &PhpArray) -> Value {
    Value::Int(i64::try_from(items.len()).unwrap_or(i64::MAX))
}

/// An array as a collection; any other value as it is.
pub fn wrap(value: Value) -> Value {
    match value {
        Value::Array(items) => Collection::value(DEEP_COLLECTION, items),
        other => other,
    }
}

/// A collection as an array; any other value as it is.
pub fn unwrap(value: &Value) -> Value {
    value
        .as_object()
        .and_then(Collection::of)
        .map_or_else(|| value.clone(), |collection| collection.items().into())
}

impl PhpObject for Collection {
    fn class(&self) -> &str {
        self.class
    }

    fn properties(&self) -> PhpArray {
        PhpArray::new()
    }

    fn instance_of(&self, class: &str) -> bool {
        [
            self.class,
            DEEP_COLLECTION,
            COLLECTION,
            "ArrayAccess",
            "Countable",
            "IteratorAggregate",
            "JsonSerializable",
            "Traversable",
        ]
        .iter()
        .any(|known| known.eq_ignore_ascii_case(class))
    }

    /// `__toString()`: the items as JSON.
    fn to_php_string(&self) -> Option<PhpString> {
        super::json::encoded(&Value::Array(self.items())).to_php_string()
    }

    fn json_serialize(&self) -> Option<Result<Value, Thrown>> {
        Some(Ok(Value::Array(self.items())))
    }

    fn call_method(&self, name: &str, arguments: &[Value]) -> Option<Result<Value, Thrown>> {
        self.call(name, arguments).map(Ok)
    }

    /// The names that a template can use without `()`.
    fn methods(&self) -> Vec<String> {
        [
            "all",
            "contains",
            "count",
            "first",
            "get",
            "has",
            "implode",
            "isEmpty",
            "isNotEmpty",
            "keys",
            "last",
            "slice",
            "toArray",
            "values",
        ]
        .map(str::to_owned)
        .to_vec()
    }

    fn offset_exists(&self, offset: &Value) -> Option<Result<bool, Thrown>> {
        let items = self.items();
        let value = Key::from_value(offset).and_then(|key| items.get(&key).cloned());
        Some(Ok(value.is_some_and(|value| !value.is_null())))
    }

    fn offset_get(&self, offset: &Value) -> Option<Result<Value, Thrown>> {
        let items = self.items();
        let value = Key::from_value(offset).and_then(|key| items.get(&key).cloned());
        Some(Ok(value.map_or(Value::Null, wrap)))
    }

    fn offset_set(&self, offset: Option<&Value>, value: Value) -> Option<Result<(), Thrown>> {
        let mut items = self.items.write().unwrap_or_else(PoisonError::into_inner);
        match offset.and_then(Key::from_value) {
            Some(key) => items.insert(key, value),
            None => drop(items.push(value)),
        }
        Some(Ok(()))
    }

    fn php_count(&self) -> Option<Result<i64, Thrown>> {
        Some(Ok(i64::try_from(self.items().len()).unwrap_or(i64::MAX)))
    }

    fn iterator(&self) -> Option<Result<Box<dyn PhpIterator>, Thrown>> {
        let pairs = self
            .items()
            .iter()
            .map(|(key, value)| (key.to_value(), wrap(value.clone())))
            .collect();
        Some(Ok(Box::new(PairsIterator::new(pairs))))
    }
}

/// A collection that more than one object holds.
pub type Shared = Arc<Collection>;
