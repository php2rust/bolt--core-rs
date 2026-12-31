//! Port of `src/Json.php` of `bolt/common`, the parts that Bolt uses.

use php2rs_compatibility_tools::value::{PhpArray, Thrown, Value, json};

use crate::entity::Outcome;

/// The largest depth that PHP reads.
const DEPTH: usize = 512;

/// `Json::test()`: whether a value is the text of a JSON array or object.
pub fn is_json(value: &Value) -> bool {
    decode(value).is_some()
}

/// The value of a JSON text, `None` for any other value.
pub fn decode(value: &Value) -> Option<Value> {
    let text = value.to_php_string_or_stringable()?;
    let bytes = text.as_bytes();
    (matches!(value, Value::String(_) | Value::Object(_))
        && bytes.iter().any(|byte| matches!(byte, b'[' | b'{')))
    .then(|| json::decode_assoc(bytes, DEPTH, false).ok())
    .flatten()
}

/// The value of a JSON text; any other value as it is.
pub fn decoded(value: Value) -> Value {
    decode(&value).unwrap_or(value)
}

/// `json_encode($value)`: `false` when the value has no JSON.
pub fn encoded(value: &Value) -> Value {
    json::encode(value, 0, DEPTH)
        .ok()
        .and_then(|encoded| encoded.json)
        .map_or(Value::Bool(false), Value::from)
}

/// `json_decode($text)`: also for a number or a text. `None` when it is not
/// JSON.
pub fn decode_any(text: &[u8]) -> Option<Value> {
    json::decode_assoc(text, DEPTH, false).ok()
}

/// `Json::findScalar()`: the first value that is not a list, also in JSON.
/// `null` when there is none, where PHP has an exception.
pub fn find_scalar(value: &Value) -> Value {
    let mut value = value.clone();
    loop {
        value = match (&value, decode(&value)) {
            (_, Some(decoded)) => decoded,
            (Value::Array(items), None) => items
                .first()
                .map_or(Value::Null, |(_, first)| first.clone()),
            _ => return value,
        };
    }
}

/// `Json::findArray()`: the first list that is not in JSON.
pub fn find_array(value: &Value) -> Outcome<PhpArray> {
    let mut value = value.clone();
    loop {
        value = match (&value, decode(&value)) {
            (_, Some(decoded)) => decoded,
            (Value::Array(items), None) => match items.first() {
                Some((_, first)) if is_json(first) => first.clone(),
                _ => return Ok(items.clone()),
            },
            _ => {
                let message = "Can't find an array in provided input";
                return Err(Thrown::new("Exception", message, 0));
            }
        };
    }
}
