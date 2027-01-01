//! Port of `src/Arr.php` of `bolt/common`, for plain PHP arrays.

use php2rs_compatibility_tools::value::{Key, PhpArray, Value};

/// `$array[$key] ?? null`, without the entries that are `null`: `isset()`.
pub fn isset<'a>(array: &'a PhpArray, key: &str) -> Option<&'a Value> {
    array
        .get_bytes(key.as_bytes())
        .filter(|value| !matches!(value, Value::Null))
}

/// `empty($array[$key])`.
pub fn is_empty(array: &PhpArray, key: &str) -> bool {
    !array
        .get_bytes(key.as_bytes())
        .is_some_and(Value::is_truthy)
}

/// `$array[$key] ??= $value`.
pub fn set_default(array: &mut PhpArray, key: &str, value: impl Into<Value>) {
    if isset(array, key).is_none() {
        array.insert(key, value.into());
    }
}

/// `(array) $value`.
pub fn cast(value: &Value) -> PhpArray {
    match value {
        Value::Null => PhpArray::new(),
        Value::Array(array) => array.clone(),
        other => PhpArray::list([other.clone()]),
    }
}

/// A value as a text, `""` for a value that has none. An object, such as a
/// field of a record, gives the text of its `__toString()`.
pub fn text(value: &Value) -> String {
    value
        .to_php_string_or_stringable()
        .map_or_default(|text| text.to_string_lossy().into_owned())
}

/// The text of the entry `key`, `""` when there is none.
pub fn text_of(array: &PhpArray, key: &str) -> String {
    isset(array, key).map_or_default(text)
}

/// The array in the entry `key`, an empty one when there is none.
pub fn part(array: &PhpArray, key: &str) -> PhpArray {
    isset(array, key).map_or_default(cast)
}

/// `implode($separator, $array)`.
pub fn implode(separator: &str, array: &PhpArray) -> String {
    array.values().map(text).collect::<Vec<_>>().join(separator)
}

/// `Arr::get()`: the value at a path with `/` between its names. `None` when
/// a part of the path is missing or `null`.
pub fn get<'a>(data: &'a PhpArray, path: &str) -> Option<&'a Value> {
    let mut parts = path.split('/');
    let mut value = isset(data, parts.next()?)?;
    for part in parts {
        let Value::Array(array) = value else {
            return None;
        };
        value = isset(array, part)?;
    }
    Some(value)
}

/// `Arr::isAssociative()`: the keys are not `0, 1, 2, ...`. An empty array is
/// not associative.
pub fn is_associative(array: &PhpArray) -> bool {
    !array.is_empty() && !array.is_list()
}

/// `Arr::replaceRecursive()`: the entries of `second` replace those of
/// `first`. Associative arrays are merged, lists are replaced, and `null`
/// does not replace an array.
#[must_use]
pub fn replace_recursive(first: &PhpArray, second: &PhpArray) -> PhpArray {
    let mut merged = first.clone();
    for (key, value) in second.iter() {
        let held = match merged.get(key) {
            Some(Value::Array(held)) => Some(held.clone()),
            _ => None,
        };
        match (held, value) {
            (Some(_), Value::Null) => {}
            (Some(held), Value::Array(new)) if is_associative(new) => {
                merged.insert(key.clone(), Value::Array(replace_recursive(&held, new)));
            }
            _ => merged.insert(key.clone(), value.clone()),
        }
    }
    merged
}

/// The key as a text.
pub fn key_text(key: &Key) -> String {
    String::from_utf8_lossy(&key.bytes()).into_owned()
}
