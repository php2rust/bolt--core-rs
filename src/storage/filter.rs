//! Port of `src/Storage/QueryParameterParser.php` and `Filter.php`: makes the
//! conditions from texts such as `>=2026-01-01`, `!draft`, `%word%`,
//! `[1, 2, 3]` and `a || b`.

use std::sync::LazyLock;

use php2rs_compatibility_tools::value::{PhpArray, Value};
use php2rs_doctrine_orm::query::expr::{Comparison, Expr};
use regex::Regex;

use crate::entity::Outcome;
use crate::error::QueryError;
use crate::support::arr;

/// How a value is compared.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Matcher {
    Below,
    AtMost,
    AtLeast,
    Above,
    IsSet,
    Differs,
    NotIn,
    In,
    Like,
    Equals,
}

/// The first expression that fits a value says how it is compared.
static MATCHERS: LazyLock<Vec<(Matcher, Regex)>> = LazyLock::new(|| {
    let word = r"[\p{L}\p{N}_/]+";
    let list = r"\[([\p{L}\p{N} ,]+)\]";
    [
        (Matcher::Below, format!(r"<\s?({word})")),
        (Matcher::AtMost, format!(r"<=\s?({word})")),
        (Matcher::AtLeast, format!(r">=\s?({word})")),
        (Matcher::Above, format!(r">\s?({word})")),
        (Matcher::IsSet, "!()$".to_owned()),
        (Matcher::Differs, format!(r"!\s?({word})")),
        (Matcher::NotIn, format!(r"!\s?{list}")),
        (Matcher::In, list.to_owned()),
        (Matcher::Like, format!("(%{word}|{word}%|%{word}%)")),
        (Matcher::Equals, format!("({word})")),
    ]
    .into_iter()
    .filter_map(|(matcher, expression)| Some((matcher, Regex::new(&expression).ok()?)))
    .collect()
});

impl Matcher {
    /// `parseValue()`: how to compare, and with what.
    fn parse(text: &str) -> (Self, Value) {
        let found = MATCHERS
            .iter()
            .find_map(|(matcher, regex)| Some((*matcher, regex, regex.captures(text)?)));
        let Some((matcher, regex, captures)) = found else {
            return (Self::Equals, text.into());
        };
        let value = match matcher {
            Self::In | Self::NotIn => {
                PhpArray::list(captures[1].split(',').map(Value::from)).into()
            }
            _ => regex.replace_all(text, "$1").as_ref().into(),
        };
        (matcher, value)
    }

    fn compare(self, column: &str, placeholder: &str) -> Outcome<Part> {
        let expr = Expr::new();
        let part = match self {
            Self::Below => expr.lt(column, placeholder).into(),
            Self::AtMost => expr.lte(column, placeholder).into(),
            Self::AtLeast => expr.gte(column, placeholder).into(),
            Self::Above => expr.gt(column, placeholder).into(),
            Self::Differs => expr.neq(column, placeholder).into(),
            Self::Like => expr.like(column, placeholder).into(),
            Self::Equals => expr.eq(column, placeholder).into(),
            Self::IsSet => Part::Text(expr.is_not_null(column)),
            Self::In => {
                let list = expr.r#in(column, placeholder)?.try_to_string()?;
                Part::Text(list.to_string_lossy().into_owned())
            }
            Self::NotIn => {
                let list = expr.not_in(column, placeholder)?.try_to_string()?;
                Part::Text(list.to_string_lossy().into_owned())
            }
        };
        Ok(part)
    }
}

/// A part of the expression of a filter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Part {
    /// `column operator placeholder`.
    Comparison {
        /// The operator of DQL.
        operator: String,
        /// The parameter, with its `:`.
        placeholder: String,
        /// The complete text.
        text: String,
    },
    /// Another DQL expression.
    Text(String),
}

impl From<Comparison> for Part {
    fn from(comparison: Comparison) -> Self {
        Self::Comparison {
            operator: comparison.get_operator().to_owned(),
            placeholder: arr::text(comparison.get_right_expr()),
            text: comparison
                .try_to_string()
                .map_or_default(|text| text.to_string_lossy().into_owned()),
        }
    }
}

impl Part {
    /// The DQL.
    pub fn text(&self) -> &str {
        match self {
            Self::Comparison { text, .. } | Self::Text(text) => text,
        }
    }
}

/// How the parts of an expression belong together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Glue {
    /// All must be true.
    And,
    /// One must be true.
    Or,
}

impl Glue {
    /// The word of DQL, with its spaces.
    pub const fn text(self) -> &'static str {
        match self {
            Self::And => " AND ",
            Self::Or => " OR ",
        }
    }

    /// `(string) new Andx($parts)`: a part that is itself a list gets
    /// parentheses.
    pub fn join<T: AsRef<str>>(self, parts: &[T]) -> String {
        let parts: Vec<String> = parts
            .iter()
            .map(AsRef::as_ref)
            .map(|part| {
                let is_list = part.contains(" AND ") || part.contains(" OR ");
                if is_list && parts.len() > 1 {
                    format!("({part})")
                } else {
                    part.to_owned()
                }
            })
            .collect();
        parts.join(self.text())
    }
}

/// The condition for one name in the `where` of a query.
#[derive(Clone, Debug)]
pub struct Filter {
    /// The name of the column, the field or the taxonomy.
    pub key: String,
    /// How the parts belong together.
    pub glue: Glue,
    /// The comparisons.
    pub parts: Vec<Part>,
    /// The parameters of the comparisons.
    pub parameters: Vec<(String, Value)>,
}

impl Filter {
    /// `getFilter()`: the condition for a name and its value.
    pub fn parse(key: &str, value: &Value) -> Outcome<Self> {
        if key.find("|||").is_some_and(|position| position > 0) {
            return Err(QueryError::MoreKeys(key.to_owned()).into());
        }
        match value {
            Value::Array(values) => Self::of_list(key, values),
            Value::String(text) => Self::of_text(key, &text.to_string_lossy()),
            value => Self::of_scalar(key, value),
        }
    }

    const fn new(key: String, glue: Glue) -> Self {
        Self {
            key,
            glue,
            parts: Vec::new(),
            parameters: Vec::new(),
        }
    }

    fn compare(&mut self, suffix: &str, text: &str) -> Outcome<()> {
        let (matcher, value) = Matcher::parse(text);
        let name = format!("{}_{suffix}", self.key);
        let column = format!("content.{}", self.key);
        self.parts
            .push(matcher.compare(&column, &format!(":{name}"))?);
        self.parameters.push((name, value));
        Ok(())
    }

    /// `defaultFilterHandler()` with a list.
    fn of_list(key: &str, values: &PhpArray) -> Outcome<Self> {
        let mut filter = Self::new(key.to_owned(), Glue::And);
        for (index, (name, value)) in values.iter().enumerate() {
            let suffix = format!("{}_{}", arr::key_text(name), index + 1);
            filter.compare(&suffix, &arr::text(value))?;
        }
        Ok(filter)
    }

    /// `multipleValueHandler()`.
    fn of_text(key: &str, text: &str) -> Outcome<Self> {
        let and = text.find("&&");
        let or = text.find("||");
        let glue = match (and, or) {
            (Some(and), Some(or)) if and > 0 && or > 0 => {
                return Err(QueryError::MixedOperators.into());
            }
            (None, None) => return Self::of_scalar(key, &text.into()),
            (Some(and), or) if or.is_none_or(|or| and < or) => Glue::And,
            _ => Glue::Or,
        };
        let mut filter = Self::new(key.to_owned(), glue);
        let values = text.replace("&&", "||");
        for (index, value) in values.split("||").enumerate() {
            // Only the spaces at the operators do not count.
            let value = if index == 0 {
                value
            } else {
                value.trim_start_matches(' ')
            };
            let is_last = index == values.matches("||").count();
            let value = if is_last {
                value
            } else {
                value.trim_end_matches(' ')
            };
            // The numbers are those of all the pieces, without the operators.
            filter.compare(&(index + 1).to_string(), value)?;
        }
        Ok(filter)
    }

    /// `defaultFilterHandler()`, `numericValueHandler()` and
    /// `booleanValueHandler()`: a number stays a number.
    fn of_scalar(key: &str, value: &Value) -> Outcome<Self> {
        let mut filter = Self::new(key.to_owned(), Glue::And);
        let text = arr::text(value);
        filter.compare("1", &text)?;
        if matches!(value, Value::Int(_) | Value::Float(_) | Value::Bool(_)) {
            for (_, parameter) in &mut filter.parameters {
                if *parameter == Value::from(text.as_str()) {
                    *parameter = value.clone();
                }
            }
        }
        Ok(filter)
    }

    /// `getExpression()`.
    pub fn expression(&self) -> String {
        let parts: Vec<&str> = self.parts.iter().map(Part::text).collect();
        self.glue.join(&parts)
    }
}
