//! Port of `src/Storage/SelectQuery.php` and `FieldQueryUtils.php`: the DQL
//! for the conditions of a query.

use std::sync::Arc;

use php2rs_compatibility_tools::date::DateTimeImmutable;
use php2rs_compatibility_tools::value::{PhpArray, Thrown, Value};
use php2rs_doctrine_orm::query_builder::QueryBuilder;
use regex::Regex;

use crate::configuration::Config;
use crate::doctrine::Manager;
use crate::doctrine::dialect::Dialect;
use crate::entity::{Content, Entity, Outcome};
use crate::error::QueryError;
use crate::site::Site;
use crate::storage::filter::{Filter, Glue, Part};
use crate::support::arr;

/// The columns of a record that a query can use.
pub const CORE_FIELDS: [&str; 6] = [
    "id",
    "createdAt",
    "modifiedAt",
    "publishedAt",
    "depublishedAt",
    "status",
];

const DATES: [&str; 4] = ["createdAt", "modifiedAt", "publishedAt", "depublishedAt"];

/// The name of a condition on all columns and all fields.
const ANYTHING: &str = "anything";
/// The name of a condition on all fields.
const ANY_FIELD: &str = "anyField";

/// `getNumericCastExpression()`: the number in the JSON list `["1"]`.
pub fn numeric_cast(column: &str) -> String {
    format!("CAST(SUBSTRING({column}, 3, LENGTH({column}) - 4) as decimal)")
}

/// `getSingleFetchMode()`: whether the query gives one record or a page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SingleFetch {
    /// It depends on the query.
    Guess,
    /// One record.
    Always,
    /// A page.
    Never,
}

/// What must be joined for the conditions.
#[derive(Default)]
struct Joins {
    references: Vec<String>,
    taxonomies: Vec<String>,
    fields: Vec<String>,
}

fn add_name(names: &mut Vec<String>, name: &str) {
    if !names.iter().any(|known| known == name) {
        names.push(name.to_owned());
    }
}

/// A query for the records of content types.
pub struct SelectQuery {
    builder: QueryBuilder,
    dialect: Dialect,
    config: Arc<Config>,
    definition: PhpArray,
    conditions: PhpArray,
    filters: Vec<Filter>,
    names: Vec<String>,
    joins: Joins,
    single_fetch: SingleFetch,
    index: usize,
}

impl SelectQuery {
    /// `setContentTypeFilter()`. The first content type gives the definitions
    /// of the fields.
    pub fn new(manager: &Manager, site: &Site, content_types: &[String]) -> Outcome<Self> {
        let mut builder = manager.create_query_builder();
        builder
            .select(vec!["content".into()])?
            .from(Content::CLASS, "content", None)?;
        let mut conditions = Vec::new();
        for (index, content_type) in content_types.iter().enumerate() {
            conditions.push(format!("content.contentType = :ct{index}"));
            builder.set_parameter(format!("ct{index}").as_str(), content_type.as_str(), None);
        }
        builder.and_where(vec![conditions.join(" OR ").into()])?;
        let config = Arc::clone(site.config());
        let definition = content_types
            .first()
            .and_then(|name| config.content_type(name));
        Ok(Self {
            builder,
            dialect: Dialect::of(&**manager),
            definition: definition.cloned().unwrap_or_default(),
            config,
            conditions: PhpArray::new(),
            filters: Vec::new(),
            names: Vec::new(),
            joins: Joins::default(),
            single_fetch: SingleFetch::Guess,
            index: 1,
        })
    }

    /// The query builder of Doctrine.
    pub const fn builder(&self) -> &QueryBuilder {
        &self.builder
    }

    /// The query builder of Doctrine, to change it.
    pub const fn builder_mut(&mut self) -> &mut QueryBuilder {
        &mut self.builder
    }

    /// The query builder of Doctrine, at the end of the work.
    pub fn into_builder(self) -> QueryBuilder {
        self.builder
    }

    /// The kind of the database.
    pub const fn dialect(&self) -> Dialect {
        self.dialect
    }

    /// The definition of the content type.
    pub const fn definition(&self) -> &PhpArray {
        &self.definition
    }

    /// A number for the names of the joins of an order.
    pub const fn index(&self) -> usize {
        self.index
    }

    /// `incrementIndex()`.
    pub const fn increment_index(&mut self) {
        self.index += 1;
    }

    /// `setSingleFetchMode()`.
    pub const fn set_single_fetch(&mut self, mode: SingleFetch) {
        self.single_fetch = mode;
    }

    /// `setParameters()`: the conditions. A search for `%%` does not count.
    pub fn set_parameters(&mut self, conditions: &PhpArray) -> Outcome<()> {
        self.conditions = conditions
            .iter()
            .filter(|(_, value)| **value != Value::from("%%"))
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect();
        self.make_filters()
    }

    /// `setParameter()`.
    pub fn set_parameter(&mut self, name: &str, value: Value) -> Outcome<()> {
        self.conditions.insert(name, value);
        self.make_filters()
    }

    /// `getParameter()`.
    pub fn parameter(&self, name: &str) -> Option<&Value> {
        self.conditions.get_bytes(name.as_bytes())
    }

    fn make_filters(&mut self) -> Outcome<()> {
        self.filters = self
            .conditions
            .iter()
            .map(|(name, value)| Filter::parse(&arr::key_text(name), value))
            .collect::<Outcome<_>>()?;
        Ok(())
    }

    /// Whether the site has a taxonomy with this slug.
    pub fn is_taxonomy(&self, name: &str) -> bool {
        let taxonomies = self.config.get("taxonomies").as_ref().map(arr::cast);
        taxonomies.is_some_and(|taxonomies| {
            taxonomies
                .values()
                .any(|taxonomy| arr::text_of(&arr::cast(taxonomy), "slug") == name)
        })
    }

    fn fields(&self) -> PhpArray {
        arr::isset(&self.definition, "fields").map_or_default(arr::cast)
    }

    /// Whether the content type has the field.
    pub fn has_field(&self, name: &str) -> bool {
        arr::isset(&self.fields(), name).is_some()
    }

    /// A setting of a field, `null` without one.
    pub fn field_setting(&self, name: &str, setting: &str) -> Value {
        let field = arr::isset(&self.fields(), name).map_or_default(arr::cast);
        arr::isset(&field, setting).cloned().unwrap_or(Value::Null)
    }

    /// `isFieldType()`.
    pub fn is_field_type(&self, name: &str, kind: &str) -> Outcome<bool> {
        if matches!(name, ANYTHING | ANY_FIELD) {
            return Ok(false);
        }
        if !self.has_field(name) {
            let slug = arr::text_of(&self.definition, "slug");
            return Err(QueryError::UnknownField(name.to_owned(), slug).into());
        }
        Ok(self.field_setting(name, "type") == Value::from(kind))
    }

    /// `build()`: adds the conditions and their parameters.
    pub fn build(&mut self) -> Outcome<()> {
        if !self.filters.is_empty() {
            let mut expressions = Vec::new();
            for index in 0..self.filters.len() {
                expressions.push(self.expression(index)?);
            }
            let expression = Glue::And.join(&expressions);
            self.builder.and_where(vec![expression.into()])?;
        }
        for filter in &self.filters {
            for (name, value) in &filter.parameters {
                let is_date = DATES.contains(&filter.key.as_str())
                    || self.field_setting(&filter.key, "type") == Value::from("date");
                let date = is_date.then(|| to_date(value)).flatten();
                let value = date.unwrap_or_else(|| value.clone());
                self.builder.set_parameter(name.as_str(), value, None);
            }
        }
        for name in &self.names {
            let parameter = format!("field_{name}");
            self.builder
                .set_parameter(parameter.as_str(), name.as_str(), None);
        }
        Ok(())
    }

    /// The condition of a filter on the column, the taxonomy or the field
    /// that it names.
    fn expression(&mut self, index: usize) -> Outcome<String> {
        let filter = &self.filters[index];
        let (key, expression) = (filter.key.clone(), filter.expression());
        if CORE_FIELDS.contains(&key.as_str()) {
            return Ok(expression);
        }
        if key == "author" {
            add_name(&mut self.joins.references, &key);
            return Ok(expression);
        }
        if self.is_taxonomy(&key) {
            return self.taxonomy_expression(&key, &expression);
        }
        if key == ANYTHING {
            add_name(&mut self.joins.references, "author");
            let start = format!("content.{ANYTHING}");
            let on = |name: &str| match expression.strip_prefix(&start) {
                Some(rest) => format!("content.{name}{rest}"),
                None => expression.clone(),
            };
            let core = Glue::Or.join(&CORE_FIELDS.map(on));
            let author = on("author");
            let taxonomy = self.taxonomy_expression(&key, &expression)?;
            let field = self.field_expression(index)?;
            return Ok(Glue::Or.join(&[core, author, taxonomy, field]));
        }
        if self.is_field_type(&key, "checkbox")? {
            self.read_checkbox(index);
        }
        self.field_expression(index)
    }

    fn taxonomy_expression(&mut self, key: &str, expression: &str) -> Outcome<String> {
        add_name(&mut self.joins.taxonomies, key);
        let column = Regex::new(r"content\.\S*")
            .map_err(|error| Thrown::new("RuntimeException", error.to_string(), 0))?;
        let slug = format!("taxonomies_{key}.slug");
        Ok(column
            .replace_all(expression, regex::NoExpand(&slug))
            .into_owned())
    }

    /// `getCheckboxFieldExpression()`: `SQLite` has `true` in the JSON, and
    /// `MySQL` compares the text `'true'`.
    fn read_checkbox(&mut self, index: usize) {
        let parameters = &mut self.filters[index].parameters;
        parameters.truncate(1);
        for (_, value) in parameters {
            let is_off = matches!(value, Value::Bool(false) | Value::Int(0))
                || *value == Value::from("0")
                || *value == Value::from("false");
            *value = match self.dialect {
                Dialect::Sqlite => Value::Bool(!is_off),
                _ if is_off => "false".into(),
                _ => "true".into(),
            };
        }
    }

    /// `getRegularFieldExpression()`: a condition on the value of a field
    /// that is not in another field.
    fn field_expression(&mut self, index: usize) -> Outcome<String> {
        let filter = &self.filters[index];
        let key = filter.key.clone();
        let value = if let [(_, value)] = filter.parameters.as_slice() {
            self.value_expression(filter, value)?
        } else {
            self.list_expression(filter)?
        };
        let mut parts = vec![value, format!("fields_{key}.parent IS NULL")];
        add_name(&mut self.joins.fields, &key);
        if !matches!(key.as_str(), ANYTHING | ANY_FIELD) {
            parts.push(format!("fields_{key}.name = :field_{key}"));
            self.names.push(key);
        }
        Ok(Glue::And.join(&parts))
    }

    fn value_expression(&self, filter: &Filter, value: &Value) -> Outcome<String> {
        let key = &filter.key;
        let operator = match filter.parts.first() {
            Some(Part::Comparison { operator, .. }) => operator.as_str(),
            _ => "",
        };
        let column = self.column(key, operator, value)?;
        if column.contains("IS NOT NULL") {
            return Ok(column.replace(&format!(":{key}"), &format!(":{key}_1")));
        }
        Ok(filter
            .expression()
            .replace(&format!("content.{key}"), &column))
    }

    /// `getMultiValueFieldWhereExpression()`.
    fn list_expression(&self, filter: &Filter) -> Outcome<String> {
        let mut parts = Vec::new();
        for (part, (_, value)) in filter.parts.iter().zip(&filter.parameters) {
            let Part::Comparison {
                operator,
                placeholder,
                ..
            } = part
            else {
                parts.push(part.text().to_owned());
                continue;
            };
            let column = self.column(&filter.key, operator, value)?;
            parts.push(if column.contains("IS NOT NULL") {
                column.replace(&format!(":{}", filter.key), placeholder)
            } else {
                format!("{column} {operator} {placeholder}")
            });
        }
        Ok(format!("({})", parts.join(filter.glue.text())))
    }

    /// `getRegularFieldLeftExpression()`: the value of a field, in the JSON of
    /// its translation.
    fn column(&self, key: &str, operator: &str, value: &Value) -> Outcome<String> {
        let column = format!("translations_{key}.value");
        if self.is_field_type(key, "number")? {
            return Ok(numeric_cast(&column));
        }
        Ok(if operator != "=" || is_bool_or_int(value) {
            self.dialect.first_text(&column)
        } else {
            self.dialect.search(&column, key)
        })
    }

    /// `doReferenceJoins()`, `doTaxonomyJoins()` and `doFieldJoins()`.
    pub fn add_joins(&mut self) -> Outcome<()> {
        let builder = &mut self.builder;
        for key in &self.joins.references {
            builder.join(&format!("content.{key}"), key, None, None, None)?;
        }
        for key in &self.joins.taxonomies {
            let alias = format!("taxonomies_{key}");
            builder.join("content.taxonomies", &alias, None, None, None)?;
        }
        for key in &self.joins.fields {
            let (fields, translations) = (format!("fields_{key}"), format!("translations_{key}"));
            builder
                .left_join("content.fields", &fields, None, None, None)?
                .left_join(
                    &format!("{fields}.translations"),
                    &translations,
                    None,
                    None,
                    None,
                )?;
        }
        Ok(())
    }

    /// `shouldReturnSingle()`: for a query with one id or one slug, and for a
    /// content type with one record.
    pub fn returns_single(&self) -> bool {
        match self.single_fetch {
            SingleFetch::Never => return false,
            SingleFetch::Always => return true,
            SingleFetch::Guess => {}
        }
        // PHP finds the condition on the id only if it is the first one.
        let is_one_id = self.filters.first().is_some_and(|filter| {
            let part = filter.parts.as_slice();
            filter.key == "id"
                && matches!(part, [Part::Comparison { operator, .. }] if operator == "=")
        });
        let mut parameters = self.filters.iter().flat_map(|filter| &filter.parameters);
        is_one_id
            || parameters.any(|(name, _)| name == "slug_1")
            || arr::isset(&self.definition, "singleton").is_some_and(Value::is_truthy)
    }
}

/// `filter_var()` with `FILTER_VALIDATE_BOOLEAN` or `FILTER_VALIDATE_INT`.
fn is_bool_or_int(value: &Value) -> bool {
    match value {
        Value::Bool(value) => *value,
        Value::Int(_) => true,
        Value::Array(_) => false,
        value => {
            let text = arr::text(value).trim().to_ascii_lowercase();
            let digits = text.strip_prefix(['-', '+']).unwrap_or(&text);
            matches!(text.as_str(), "true" | "on" | "yes")
                || (text.parse::<i64>().is_ok() && (digits == "0" || !digits.starts_with('0')))
        }
    }
}

/// Reads a text such as `today` or `in 3 weeks`, `None` for another text.
fn to_date(value: &Value) -> Option<Value> {
    let text = arr::text(value);
    if text.is_empty() {
        return None;
    }
    let date = DateTimeImmutable::new(&text, None).ok()?;
    Some(date.format("Y-m-d H:i").into())
}
