//! Port of the package `squirrelphp/twig-php-syntax`: tests and filters with
//! the names of PHP functions. The tags `foreach`, `break` and `continue` are
//! not ported.

use php2rs_compatibility_tools::value::{Thrown, Value, clock, dateparse, ops};
use twig::runtime::{Call, R};

use crate::entity::Outcome;
use crate::twig::Arguments;

fn invalid(message: String) -> Thrown {
    Thrown::new("InvalidArgumentException", message, 0)
}

/// The type that a test asks for.
fn check(arguments: Vec<Value>, is_of_type: fn(&Value) -> bool) -> Value {
    is_of_type(Arguments(arguments).value(0)).into()
}

/// Makes the functions of tests, with the signature that templates call.
macro_rules! tests {
    ($($(#[$doc:meta])* $name:ident => $check:expr,)*) => {$(
        $(#[$doc])*
        pub fn $name(_: &Call<'_>, arguments: Vec<Value>) -> R {
            Ok(check(arguments, $check))
        }
    )*};
}

tests! {
    /// `is true`.
    is_true => |value| matches!(value, Value::Bool(true)),
    /// `is false`.
    is_false => |value| matches!(value, Value::Bool(false)),
    /// `is array`.
    is_array => |value| matches!(value, Value::Array(_)),
    /// `is bool`.
    is_bool => |value| matches!(value, Value::Bool(_)),
    /// `is callable`: only a closure, because the port has no PHP functions.
    is_callable => |value| {
        value.as_object().is_some_and(|object| object.instance_of("Closure"))
    },
    /// `is float`.
    is_float => |value| matches!(value, Value::Float(_)),
    /// `is int`.
    is_int => |value| matches!(value, Value::Int(_)),
    /// `is object`.
    is_object => |value| matches!(value, Value::Object(_)),
    /// `is scalar`.
    is_scalar => is_scalar_value,
    /// `is string`.
    is_string => |value| matches!(value, Value::String(_)),
}

const fn is_scalar_value(value: &Value) -> bool {
    matches!(
        value,
        Value::Bool(_) | Value::Int(_) | Value::Float(_) | Value::String(_)
    )
}

/// `validateType()`: a value that a filter can change to another type.
fn scalar(arguments: Vec<Value>, filter: &str) -> Outcome<Value> {
    let arguments = Arguments(arguments);
    let value = arguments.value(0);
    if value.is_null() || is_scalar_value(value) {
        return Ok(value.clone());
    }
    if value.as_object().is_some_and(|object| object.is_stringable()) {
        return ops::to_string(value).map(Value::String);
    }
    Err(invalid(format!(
        "Non-scalar value given to {filter} filter"
    )))
}

/// `|intval`.
pub fn intval(_: &Call<'_>, arguments: Vec<Value>) -> R {
    Ok(ops::to_int(&scalar(arguments, "intval")?).into())
}

/// `|floatval`.
pub fn floatval(_: &Call<'_>, arguments: Vec<Value>) -> R {
    Ok(ops::to_float(&scalar(arguments, "floatval")?).into())
}

/// `|strval`.
pub fn strval(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let value = scalar(arguments, "strval")?;
    Ok(Value::String(ops::to_string(&value)?))
}

/// `|boolval`.
pub fn boolval(_: &Call<'_>, arguments: Vec<Value>) -> R {
    Ok(scalar(arguments, "boolval")?.is_truthy().into())
}

/// `|strtotime`.
pub fn strtotime(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let arguments = Arguments(arguments);
    let text = arguments.text(0)?;
    let now = match arguments.value(1) {
        Value::Null => clock::time(),
        _ => arguments.int(1),
    };
    match dateparse::strtotime(text.as_bytes(), now) {
        Ok(Some(time)) => Ok(time.into()),
        Ok(None) | Err(_) => {
            let message = format!("Given time string for strtotime seems to be invalid: {text}");
            Err(invalid(message).into())
        }
    }
}
