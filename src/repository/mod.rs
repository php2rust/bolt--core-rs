//! Port of `src/Repository/*.php`: the queries that are always the same.

use php2rs_compatibility_tools::value::Value;
use php2rs_doctrine_orm::query::Query;
use php2rs_doctrine_orm::query::context::HYDRATE_OBJECT;
use php2rs_doctrine_orm::run_now::run_now;

pub mod content;
pub mod field;
pub mod log;
pub mod media;
pub mod pager;
pub mod relation;
pub mod reset_password_request;
pub mod taxonomy;
pub mod user;

pub use pager::Pager;

use crate::doctrine::Manager;
use crate::entity::{Entity, Outcome};
use crate::support::arr;

/// A query with its parameters.
pub(crate) fn query(manager: &Manager, dql: &str, parameters: Vec<(&str, Value)>) -> Query {
    let query = manager.create_query(dql);
    for (name, value) in parameters {
        query.set_parameter(name, value, None);
    }
    query
}

/// `getResult()`.
fn all<T: Entity>(query: &Query) -> Outcome<Vec<T>> {
    let result = run_now(query.get_result(HYDRATE_OBJECT))?;
    Ok(arr::cast(&result)
        .values()
        .filter_map(T::of_value)
        .collect())
}

/// `setMaxResults(1)->getOneOrNullResult()`.
fn one<T: Entity>(query: &Query) -> Outcome<Option<T>> {
    query.set_max_results(Some(1));
    let result = run_now(query.get_one_or_null_result(None))?;
    Ok(T::of_value(&result))
}
