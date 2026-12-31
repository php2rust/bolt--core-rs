//! The Doctrine collections in the properties of the entities.

use php2rs_compatibility_tools::value::{PhpArray, Value};
use php2rs_doctrine_orm::collection_object::{self, ArrayCollectionObject};
use php2rs_doctrine_orm::run_now::run_now;

use crate::entity::{Entity, Outcome};

/// A collection with these elements.
pub fn of(elements: PhpArray) -> Value {
    ArrayCollectionObject::value(elements)
}

/// A collection without elements.
pub fn empty() -> Value {
    of(PhpArray::new())
}

/// The elements of a collection that are of the class of `T`.
pub fn elements<T: Entity>(collection: &Value) -> Outcome<Vec<T>> {
    if collection.is_null() {
        return Ok(Vec::new());
    }
    let values = run_now(collection_object::get_values(collection))?;
    Ok(values.iter().filter_map(T::of_value).collect())
}

/// The elements for which `is_kept` is true, with their keys: `filter()`.
pub fn filter<T: Entity>(
    collection: &Value,
    is_kept: impl Fn(&T) -> Outcome<bool>,
) -> Outcome<Value> {
    let mut kept = PhpArray::new();
    for (key, value) in &run_now(collection_object::to_array(collection))? {
        if let Some(element) = T::of_value(value)
            && is_kept(&element)?
        {
            kept.insert(key.clone(), value.clone());
        }
    }
    Ok(of(kept))
}

/// Adds an element that is not in the collection. Gives whether it was added.
pub fn add_new(collection: &Value, element: &impl Entity) -> Outcome<bool> {
    let element = element.value();
    if run_now(collection_object::contains(collection, &element))? {
        return Ok(false);
    }
    collection_object::add(collection, element)?;
    Ok(true)
}

/// `removeElement()`: gives whether the element was in the collection.
pub fn remove(collection: &Value, element: &impl Entity) -> Outcome<bool> {
    run_now(collection_object::remove_element(
        collection,
        &element.value(),
    ))
}
