//! Port of `src/Storage/Directive/*.php`: the parameters of a query that are
//! not conditions.

use std::fmt::Write as _;

use php2rs_compatibility_tools::value::ops::to_int;
use php2rs_compatibility_tools::value::{PhpArray, Thrown, Value, numeric};

use crate::doctrine::dialect::Dialect;
use crate::entity::Outcome;
use crate::storage::order;
use crate::storage::select::{SelectQuery, SingleFetch};
use crate::support::arr;

const NAMES: [&str; 9] = [
    "limit",
    "order",
    "page",
    "printquery",
    "returnsingle",
    "returnmultiple",
    "latest",
    "earliest",
    "random",
];

/// The number of records without a `limit`, so that a query does not read
/// the complete table.
const DEFAULT_LIMIT: i64 = 20;

/// The directives of a query, in their order.
#[derive(Debug)]
pub struct Directives {
    values: Vec<(String, Value)>,
    printed: String,
}

impl Directives {
    /// `parseDirectives()`: takes the directives out of the parameters.
    pub fn split(parameters: &PhpArray) -> (Self, PhpArray) {
        let mut directives = Self {
            values: vec![("limit".to_owned(), DEFAULT_LIMIT.into())],
            printed: String::new(),
        };
        let mut conditions = PhpArray::new();
        for (key, value) in parameters {
            let name = arr::key_text(key);
            if NAMES.contains(&name.as_str()) {
                directives.set(&name, value.clone());
            } else {
                conditions.insert(key.clone(), value.clone());
            }
        }
        (directives, conditions)
    }

    /// Adds a directive, or gives it another value.
    pub fn set(&mut self, name: &str, value: Value) {
        match self.values.iter_mut().find(|(known, _)| known == name) {
            Some((_, known)) => *known = value,
            None => self.values.push((name.to_owned(), value)),
        }
    }

    fn number(&self, name: &str) -> Option<i64> {
        let (_, value) = self.values.iter().find(|(known, _)| known == name)?;
        (!value.is_null()).then(|| to_int(value))
    }

    /// The number of records on a page.
    pub fn limit(&self) -> i64 {
        self.number("limit").unwrap_or_default()
    }

    /// The number of the page, if the query has one.
    pub fn page(&self) -> Option<i64> {
        self.number("page")
    }

    /// The HTML of `printquery`.
    pub fn printed(&self) -> &str {
        &self.printed
    }

    /// `runDirectives()`. A directive can add another one, which then runs
    /// after the others.
    pub fn run(&mut self, select: &mut SelectQuery) -> Outcome<()> {
        let mut waiting = Self {
            values: self.values.clone(),
            printed: String::new(),
        };
        while !waiting.values.is_empty() {
            let (name, value) = waiting.values.remove(0);
            match name.as_str() {
                "limit" => {
                    let limit = int_argument("LimitDirective", &value)?;
                    select.builder_mut().set_max_results(Some(limit))?;
                }
                // The handler of the query uses it; PHP checks its type.
                "page" => {
                    int_argument("PageDirective", &value)?;
                }
                "order" => order::apply(select, &arr::text(&value))?,
                "latest" => waiting.set("order", "-publishedAt".into()),
                "earliest" => waiting.set("order", "id".into()),
                "random" => shuffle(select)?,
                "returnsingle" => select.set_single_fetch(SingleFetch::Always),
                "returnmultiple" => select.set_single_fetch(SingleFetch::Never),
                "printquery" => self.printed = print(select)?,
                _ => {}
            }
        }
        Ok(())
    }
}

/// The parameter `int` of a directive.
fn int_argument(class: &str, value: &Value) -> Outcome<i64> {
    let number = match value {
        Value::String(text) => numeric::int_argument(text.as_bytes()),
        Value::Null | Value::Array(_) | Value::Object(_) => None,
        value => Some(to_int(value)),
    };
    number.ok_or_else(|| {
        let message = format!(
            "Bolt\\Storage\\Directive\\{class}::__invoke(): Argument #2 must be of type int, {} given",
            value.gettype()
        );
        Thrown::new("TypeError", message, 0)
    })
}

/// `RandomDirectiveHandler`.
fn shuffle(select: &mut SelectQuery) -> Outcome<()> {
    let random = match select.dialect() {
        Dialect::Sqlite => "RAND(1) as HIDDEN rand",
        Dialect::PostgreSql => "RAND(2) as HIDDEN rand",
        Dialect::MySql => "RAND(0) as HIDDEN rand",
    };
    let builder = select.builder_mut();
    builder.add_select(vec![random.into()])?;
    builder.order_by("rand", None)?;
    Ok(())
}

/// `PrintQueryDirective`.
fn print(select: &SelectQuery) -> Outcome<String> {
    let builder = select.builder();
    let mut dql = builder.get_dql()?;
    for word in ["INNER", "WHERE", "ORDER"] {
        dql = dql.replace(word, &format!("\n{word}"));
    }
    let mut list = String::new();
    for parameter in builder.get_parameters() {
        let name = parameter.get_name();
        let value = arr::text(parameter.get_value());
        dql = dql.replace(
            &format!(":{name}"),
            &format!("<b title=\"{value}\">:{name}</b>"),
        );
        // Writing to a string cannot fail.
        let _ = write!(list, "<li><code>{name}</code>: <code>{value}</code></li>");
    }
    Ok(format!("<code>{dql}</code><ul>{list}</ul>"))
}
