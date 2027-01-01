//! Port of `src/Twig/*Extension.php`: the functions and filters that the
//! templates of a site use. `bolt_build` declares them to the compiler of
//! the templates by their paths in this module.

use php2rs_compatibility_tools::value::{PhpArray, Value, ops};
use twig::Environment;
use twig::runtime::{Context, R};

use crate::entity::{Content, Outcome};
use crate::storage::content_for_twig;
use crate::support::arr;
use crate::support::collection::unwrap;
use crate::{notifications, site};

pub mod choice;
pub mod extension;
pub mod field;
pub mod image;
pub mod interpreted;
pub mod list;
pub mod locale;
pub mod page;
pub mod php_syntax;
pub mod record;
pub mod related;
pub mod rich_text;
pub mod text;

/// The arguments of a call. The compiler has put them in the order of the
/// parameters and has added the default values.
struct Arguments(Vec<Value>);

impl Arguments {
    fn value(&self, index: usize) -> &Value {
        self.0.get(index).unwrap_or(&Value::Null)
    }

    /// A parameter of the type `string`.
    fn text(&self, index: usize) -> Outcome<String> {
        let text = ops::to_string(self.value(index))?;
        Ok(text.to_string_lossy().into_owned())
    }

    /// A parameter of the type `?string`.
    fn optional_text(&self, index: usize) -> Outcome<Option<String>> {
        if self.value(index).is_null() {
            return Ok(None);
        }
        self.text(index).map(Some)
    }

    /// A parameter of the type `int`, `0` for `null`.
    fn int(&self, index: usize) -> i64 {
        ops::to_int(self.value(index))
    }

    /// A parameter of the type `bool`.
    fn is_on(&self, index: usize) -> bool {
        self.value(index).is_truthy()
    }

    /// A parameter of the type `array`, or a collection.
    fn array(&self, index: usize) -> PhpArray {
        arr::cast(&unwrap(self.value(index)))
    }

    /// A parameter that is a record.
    fn content(&self, index: usize) -> Option<Content> {
        crate::entity::Entity::of_value(self.value(index))
    }
}

/// `null` for a value that is not there.
fn or_null(value: Option<impl Into<Value>>) -> Value {
    value.map_or(Value::Null, Into::into)
}

/// Renders a template as a text.
fn render(env: &Environment, template: &str, context: Context) -> R<String> {
    let html = env.render(template.as_bytes(), context)?;
    Ok(String::from_utf8_lossy(&html).into_owned())
}

/// Tells the author of a template that a function is used in a wrong way.
fn warn(subject: &str, body: &str) -> R {
    notifications::warn(subject, body)?;
    Ok(Value::Null)
}

/// `{% setcontent %}`: the records for the text of a query. The directive
/// `printquery` writes the query in the output.
pub fn setcontent(
    _env: &Environment,
    content_type: &Value,
    arguments: &Value,
    conditions: &Value,
    out: &mut Vec<u8>,
) -> R {
    let parameters = PhpArray::merge(&[&arr::cast(conditions), &arr::cast(arguments)]);
    let text = ops::to_string(content_type)?;
    let services = site::current()?.services()?;
    let (found, printed) =
        content_for_twig(services.manager(), &text.to_string_lossy(), &parameters)?;
    out.extend_from_slice(printed.as_bytes());
    Ok(found.into_value())
}
