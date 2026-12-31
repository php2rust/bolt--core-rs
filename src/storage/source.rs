//! The first part of `src/Storage/ContentQueryParser.php`: the text of a
//! query.

use php2rs_compatibility_tools::value::Value;
use php2rs_compatibility_tools::value::numeric::is_numeric;

use crate::configuration::Config;
use crate::entity::Outcome;
use crate::error::QueryError;
use crate::support::arr;

/// Which records the text of a query names.
#[derive(Debug)]
pub struct Source {
    /// The slugs of the content types.
    pub content_types: Vec<String>,
    /// The number of records in a text such as `pages/search/5`.
    pub limit: Option<Value>,
    identifier: String,
}

impl Source {
    /// `parseContent()` and `parseOperation()`.
    pub fn parse(text: &str, config: &Config) -> Outcome<Self> {
        let names = text.trim_start_matches('/').split('/').next();
        let mut content_types = Vec::new();
        for name in names.unwrap_or_default().split(['(', ')', ',']) {
            if name.is_empty() {
                continue;
            }
            let definition = config
                .content_type(name)
                .ok_or_else(|| QueryError::UnknownContentType(name.to_owned()))?;
            content_types.push(arr::text_of(definition, "slug"));
        }
        if content_types.is_empty() {
            return Err(QueryError::NoContentType(text.to_owned()).into());
        }
        let mut parts: Vec<&str> = text.split('/').skip(1).collect();
        let mut limit = None;
        let operation = parts.first().copied().unwrap_or_default();
        if matches!(operation, "search" | "select" | "namedselect") {
            parts.remove(0);
            if parts
                .first()
                .is_some_and(|part| is_numeric(part.as_bytes()))
            {
                limit = Some(parts.remove(0).into());
            }
        }
        Ok(Self {
            content_types,
            limit,
            identifier: parts.join(","),
        })
    }

    /// `IdentifiedSelectHandler`: the condition for a text such as `page/5`
    /// or `page/about`.
    pub fn condition(&self) -> Option<(&'static str, &str)> {
        let identifier = self.identifier.as_str();
        if identifier.is_empty() || identifier == "0" {
            return None;
        }
        let name = if is_numeric(identifier.as_bytes()) {
            "id"
        } else {
            "slug"
        };
        Some((name, identifier))
    }
}
