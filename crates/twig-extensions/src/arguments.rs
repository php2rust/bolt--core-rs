//! The arguments of a filter, with the types that the PHP methods declare.

use php2rs_compatibility_tools::value::{PhpArray, PhpString, Thrown, Value, ops};

/// The arguments of a call, in the order of the parameters.
pub struct Arguments {
    /// The class and the method, for messages.
    method: &'static str,
    values: Vec<Value>,
}

impl Arguments {
    pub const fn new(method: &'static str, values: Vec<Value>) -> Self {
        Self { method, values }
    }

    pub fn value(&self, index: usize) -> &Value {
        self.values.get(index).unwrap_or(&Value::Null)
    }

    /// The error for an argument of a wrong type.
    fn type_error(&self, index: usize, name: &str, expected: &str) -> Thrown {
        let message = format!(
            "Jasny\\Twig\\{}(): Argument #{} (${name}) must be of type {expected}, {} given",
            self.method,
            index + 1,
            self.value(index).debug_type()
        );
        Thrown::new("TypeError", message, 0)
    }

    /// A parameter of the type `?string`.
    pub fn optional_text(&self, index: usize, name: &str) -> Result<Option<PhpString>, Thrown> {
        match self.value(index) {
            Value::Null => Ok(None),
            Value::Array(_) => Err(self.type_error(index, name, "?string")),
            Value::Object(object) if !object.is_stringable() => {
                Err(self.type_error(index, name, "?string"))
            }
            value => ops::to_string(value).map(Some),
        }
    }

    /// A parameter of the type `string`.
    pub fn text(&self, index: usize, name: &str) -> Result<PhpString, Thrown> {
        match self.optional_text(index, name) {
            Ok(Some(text)) => Ok(text),
            _ => Err(self.type_error(index, name, "string")),
        }
    }

    /// A parameter of the type `?array`.
    pub fn optional_array(&self, index: usize, name: &str) -> Result<Option<&PhpArray>, Thrown> {
        match self.value(index) {
            Value::Null => Ok(None),
            Value::Array(array) => Ok(Some(array)),
            _ => Err(self.type_error(index, name, "?array")),
        }
    }

    /// A parameter of the type `int`.
    pub fn int(&self, index: usize) -> i64 {
        ops::to_int(self.value(index))
    }
}

/// `(array) $value`; the members of an object that a template can read.
pub fn cast(value: &Value) -> PhpArray {
    match value {
        Value::Null => PhpArray::new(),
        Value::Array(array) => array.clone(),
        Value::Object(object) => object.public_properties(),
        value => PhpArray::list([value.clone()]),
    }
}

/// A text as a value.
pub fn text(bytes: impl Into<PhpString>) -> Value {
    Value::String(bytes.into())
}
