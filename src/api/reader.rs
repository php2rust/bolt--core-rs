//! Reads the things of the API: `Bolt\Api\Extensions\ContentExtension` with
//! the providers of API Platform for lists and for single things.

use php2rs_compatibility_tools::value::{PhpArray, Value, ops};
use php2rs_doctrine_orm::query::context::HYDRATE_OBJECT;
use php2rs_doctrine_orm::run_now::run_now;
use symfony_http_foundation::request_stack::RequestHandle;
use symfony_http_kernel::exception::{HttpArgs, HttpException, Throwable};

use crate::api::Resource;
use crate::api::filters::{Conditions, Refused};
use crate::api::format::{Format, JSON_API};
use crate::controller::throwable;
use crate::doctrine::Manager;
use crate::entity::{Outcome, status};
use crate::repository::{Pager, query};
use crate::site;
use crate::support::arr;

/// The number of things on a page of a list.
pub(super) const PER_PAGE: i64 = 30;

/// Lets a query find only what a visitor of the site can see: the published
/// records of content types that have pages, their fields, and the relations
/// between them.
fn only_visible(conditions: &mut Conditions, resource: Resource) -> Outcome<()> {
    let records: &[&str] = match resource {
        Resource::Contents => &["o"],
        Resource::Fields => {
            conditions.joins.push_str(" INNER JOIN o.content c");
            &["c"]
        }
        Resource::Relations => {
            let joins = " INNER JOIN o.fromContent relation_from \
                         INNER JOIN o.toContent relation_to";
            conditions.joins.push_str(joins);
            &["relation_from", "relation_to"]
        }
    };
    let published = conditions.parameter(status::PUBLISHED);
    let hidden = without_pages()?;
    let hidden = (!hidden.is_empty()).then(|| conditions.parameter(hidden));
    for record in records {
        conditions
            .wheres
            .push(format!("{record}.status = {published}"));
        if let Some(hidden) = &hidden {
            let condition = format!("{record}.contentType NOT IN ({hidden})");
            conditions.wheres.push(condition);
        }
    }
    Ok(())
}

/// The content types without pages.
fn without_pages() -> Outcome<PhpArray> {
    let types = site::current()?.config().get("contenttypes");
    let types = types.as_ref().map_or_default(arr::cast);
    let hidden = types
        .values()
        .map(arr::cast)
        .filter(|definition| arr::isset(definition, "viewless").is_some_and(Value::is_truthy));
    let slugs = hidden.map(|definition| arr::text_of(&definition, "slug").into());
    Ok(PhpArray::list(slugs))
}

fn find(
    manager: &Manager,
    resource: Resource,
    conditions: Conditions,
) -> php2rs_doctrine_orm::query::Query {
    let Conditions {
        joins,
        wheres,
        parameters,
    } = conditions;
    let dql = format!(
        "SELECT o FROM {} o{joins} WHERE {} ORDER BY o.id ASC",
        resource.class(),
        wheres.join(" AND ")
    );
    let parameters = parameters
        .iter()
        .map(|(name, value)| (&**name, value.clone()));
    query(manager, &dql, parameters.collect())
}

/// One thing, by the number in its address.
pub fn item(manager: &Manager, resource: Resource, id: i64) -> Outcome<Option<Value>> {
    let mut conditions = Conditions::default();
    let id = conditions.parameter(id);
    conditions.wheres.push(format!("o.id = {id}"));
    only_visible(&mut conditions, resource)?;
    let query = find(manager, resource, conditions);
    let found = run_now(query.get_result(HYDRATE_OBJECT))?;
    Ok(arr::cast(&found).values().next().cloned())
}

/// The parameters of a request for a list. In JSON:API the parameters can be
/// in `filter[...]` and in `page[...]` too.
pub fn filters(request: &RequestHandle, format: Format) -> PhpArray {
    let mut parameters = request.with(|request| request.query().all().clone());
    if format != JSON_API {
        return parameters;
    }
    for group in ["filter", "page"] {
        if let Some(Value::Array(members)) = arr::isset(&parameters, group).cloned() {
            parameters.remove(&group.into());
            for (name, value) in &members {
                parameters.insert(name.clone(), value.clone());
            }
        }
    }
    parameters
}

/// A part of a list, and the number of all things in it. `range` is that of
/// [`Pager::window`].
pub(super) fn window(
    manager: &Manager,
    resource: Resource,
    filters: &PhpArray,
    range: impl FnOnce(i64) -> (i64, i64),
) -> Result<(PhpArray, i64), Refused> {
    let mut conditions = Conditions::default();
    only_visible(&mut conditions, resource)?;
    conditions.filter(manager, resource, filters)?;
    Ok(Pager::window(find(manager, resource, conditions), range)?)
}

/// The page of a list that a request asks for. `content` is the record that
/// the fields are of.
pub fn collection(
    manager: &Manager,
    resource: Resource,
    parameters: &PhpArray,
    content: Option<i64>,
) -> Result<Pager, Throwable> {
    let refused = |message: &str| HttpException::bad_request(HttpArgs::message(message));
    let page = arr::isset(parameters, "page").map_or(1, ops::to_int);
    if page < 1 {
        return Err(refused("Page should not be less than 1").throwable());
    }
    if (page - 1).checked_mul(PER_PAGE).is_none() {
        return Err(refused("Page parameter is too large.").throwable());
    }
    let read = || -> Result<Pager, Refused> {
        let mut conditions = Conditions::default();
        if let Some(content) = content {
            let content = conditions.parameter(content);
            conditions.wheres.push(format!("o.content = {content}"));
        }
        only_visible(&mut conditions, resource)?;
        conditions.filter(manager, resource, parameters)?;
        let query = find(manager, resource, conditions);
        Pager::unchecked(query, page, PER_PAGE).map_err(Refused::Failed)
    };
    read().map_err(|error| match error {
        Refused::Address => refused(
            "Invalid URI: A URI must not start nor end with ASCII control characters or spaces.",
        )
        .throwable(),
        Refused::Failed(error) => throwable(error),
    })
}
