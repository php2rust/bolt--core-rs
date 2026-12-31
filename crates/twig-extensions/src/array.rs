//! Port of `src/ArrayExtension.php`.

use php2rs_compatibility_tools::value::numeric::{Number, leading_numeric_value};
use php2rs_compatibility_tools::value::{PhpArray, Thrown, Value, ops};
use twig::runtime::{Call, R};

use crate::arguments::{Arguments, cast, text as text_value};

/// A member as `array_sum()` reads it: `None` for one that it leaves out.
fn number(value: &Value) -> Option<Value> {
    match value {
        Value::Array(_) | Value::Object(_) => None,
        Value::Int(_) | Value::Float(_) => Some(value.clone()),
        Value::String(text) => Some(match leading_numeric_value(text.as_bytes()) {
            Some(Number::Int(number)) => number.into(),
            Some(Number::Float(number)) => number.into(),
            None => 0.into(),
        }),
        value => Some(ops::to_int(value).into()),
    }
}

/// `array_sum()` or `array_product()`, as a whole number.
fn fold(
    arguments: &Arguments,
    first: i64,
    operator: fn(&Value, &Value) -> Result<Value, Thrown>,
) -> R {
    let Some(array) = arguments.optional_array(0, "array")? else {
        return Ok(Value::Null);
    };
    let mut result = Value::from(first);
    for number in array.values().filter_map(number) {
        result = operator(&result, &number)?;
    }
    Ok(ops::to_int(&result).into())
}

/// `|sum`.
pub fn sum(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let arguments = Arguments::new("ArrayExtension::sum", arguments);
    fold(&arguments, 0, ops::add)
}

/// `|product`.
pub fn product(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let arguments = Arguments::new("ArrayExtension::product", arguments);
    fold(&arguments, 1, ops::mul)
}

/// `|values`.
#[expect(
    clippy::unnecessary_wraps,
    reason = "compiled templates call all functions in one way"
)]
pub fn values(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let arguments = Arguments::new("ArrayExtension::values", arguments);
    let array = arguments.value(0);
    if array.is_null() {
        return Ok(Value::Null);
    }
    Ok(PhpArray::list(cast(array).values().cloned()).into())
}

/// `|as_array`.
#[expect(
    clippy::unnecessary_wraps,
    reason = "compiled templates call all functions in one way"
)]
pub fn as_array(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let arguments = Arguments::new("ArrayExtension::asArray", arguments);
    Ok(cast(arguments.value(0)).into())
}

/// `|html_attr`. As in PHP, a quote in a value gets a backslash, which is no
/// protection in HTML: do not use this filter for the texts of visitors.
pub fn html_attributes(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let arguments = Arguments::new("ArrayExtension::htmlAttributes", arguments);
    let array = match arguments.value(0) {
        Value::Null => return Ok(Value::Null),
        Value::Array(array) => array.clone(),
        Value::Object(object) => object.public_properties(),
        // A loop over another value has no steps.
        _ => PhpArray::new(),
    };
    let mut html = Vec::new();
    for (key, value) in array.iter() {
        let text = match value {
            Value::Null | Value::Bool(false) => continue,
            Value::Bool(true) => key.bytes().into_owned(),
            value => ops::to_string(value)?.as_bytes().to_vec(),
        };
        html.push(b' ');
        html.extend_from_slice(&key.bytes());
        html.extend_from_slice(b"=\"");
        for byte in text {
            if byte == b'"' {
                html.push(b'\\');
            }
            html.push(byte);
        }
        html.push(b'"');
    }
    Ok(text_value(html.trim_ascii()))
}
