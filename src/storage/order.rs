//! Port of `src/Storage/Directive/OrderDirective.php`.

use std::sync::LazyLock;

use php2rs_doctrine_orm::query::expr::Order;
use regex::Regex;

use crate::entity::Outcome;
use crate::repository::content::sort_by;
use crate::storage::select::{CORE_FIELDS, SelectQuery, numeric_cast};
use crate::support::arr;
use crate::{notifications, site};

static FIELD_NAMES: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"\{(\w+)\}").ok());

/// `ContentHelper::getFieldNames()`: the fields in a format such as
/// `{firstname} {lastname}`.
fn field_names(format: &str) -> Vec<String> {
    let names = FIELD_NAMES.as_ref().into_iter();
    names
        .flat_map(|names| names.captures_iter(format))
        .map(|name| name[1].to_owned())
        .collect()
}

/// Sorts the records by one or more names with commas between them, each with
/// a `-` before it or a `DESC` after it for the other direction.
pub fn apply(select: &mut SelectQuery, order: &str) -> Outcome<()> {
    if order.is_empty() {
        return Ok(());
    }
    select.builder_mut().reset_dql_part("orderBy");
    let title_format = arr::isset(select.definition(), "title_format").map(arr::text);
    let orders: Vec<&str> = if order.contains(',') {
        order.split(',').map(str::trim).collect()
    } else {
        vec![order]
    };
    for order in orders {
        let (name, direction) = sort_by(order);
        let names = match &title_format {
            Some(format) if name == "title" => field_names(format),
            _ => vec![name],
        };
        for name in names {
            add(select, &name, direction)?;
        }
    }
    Ok(())
}

/// `setOrderBy()`.
fn add(select: &mut SelectQuery, name: &str, direction: &str) -> Outcome<()> {
    let direction = Some(Order::from(direction));
    let (name, column) = name.split_once('.').unwrap_or((name, "name"));
    let index = select.index();
    if CORE_FIELDS.contains(&name) {
        let column = format!("content.{name}");
        select
            .builder_mut()
            .add_order_by(column.as_str(), direction)?;
    } else if name == "author" {
        select
            .builder_mut()
            .left_join("content.author", "user", None, None, None)?
            .add_order_by("user.username", direction)?;
    } else if select.is_taxonomy(name) {
        let (alias, slug) = (
            format!("taxonomy_{index}"),
            format!("taxonomy_slug_{index}"),
        );
        select
            .builder_mut()
            .left_join("content.taxonomies", &alias, None, None, None)?
            .and_where(vec![format!("{alias}.type = :{slug}").into()])?
            .set_parameter(slug.as_str(), name, None)
            .add_order_by(format!("{alias}.{column}").as_str(), direction)?;
    } else if select.has_field(name) {
        add_field(select, name, direction)?;
    } else {
        let body = format!(
            "A query with ordering on a Field or Taxonomy (`{name}`) that's not defined, will \
             yield unexpected results. Update your `{{% setcontent %}}`-statement"
        );
        let subject = "Incorrect OrderBy clause for field that does not exist";
        notifications::warn(subject, &body)?;
    }
    Ok(())
}

/// Sorts by the value of a field: as a number, or as a text without a
/// difference between large and small letters.
fn add_field(select: &mut SelectQuery, name: &str, direction: Option<Order>) -> Outcome<()> {
    let index = select.index();
    let (fields, parameter) = (format!("fields_order_{index}"), format!("order_{index}"));
    let translations = format!("translations_order_{index}");
    let is_localized = select.field_setting(name, "localize").is_truthy();
    let value = format!("{translations}.value");
    let sort = if select.is_field_type(name, "number")? {
        numeric_cast(&value)
    } else {
        format!("lower(CAST({value} as TEXT))")
    };
    let builder = select.builder_mut();
    builder
        .left_join("content.fields", &fields, None, None, None)?
        .left_join(
            &format!("{fields}.translations"),
            &translations,
            None,
            None,
            None,
        )?
        .and_where(vec![format!("{fields}.name = :{parameter}").into()])?
        .set_parameter(parameter.as_str(), name, None);
    if is_localized {
        let site = site::current()?;
        let locale = site.locale().unwrap_or_else(|| site.default_locale());
        let parameter = format!("{parameter}_locale");
        builder
            .and_where(vec![format!("{translations}.locale = :{parameter}").into()])?
            .set_parameter(parameter.as_str(), locale, None);
    }
    builder.add_order_by(sort.as_str(), direction)?;
    select.increment_index();
    Ok(())
}
