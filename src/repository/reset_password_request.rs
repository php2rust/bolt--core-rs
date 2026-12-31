//! Port of `src/Repository/ResetPasswordRequestRepository.php`, which has the
//! queries of `symfonycasts/reset-password-bundle`.

use php2rs_compatibility_tools::date::DateTimeImmutable;
use php2rs_compatibility_tools::value::Value;
use php2rs_doctrine_orm::run_now::run_now;

use crate::doctrine::Manager;
use crate::entity::{Entity, Outcome, ResetPasswordRequest, User};
use crate::repository::{one, query};

/// `findResetPasswordRequest()`: by the public part of the token.
pub fn by_selector(manager: &Manager, selector: &str) -> Outcome<Option<ResetPasswordRequest>> {
    let dql = "SELECT t FROM Bolt\\Entity\\ResetPasswordRequest t WHERE t.selector = :selector";
    one(&query(manager, dql, vec![("selector", selector.into())]))
}

/// The last request of a user.
pub fn last_of(manager: &Manager, user: &User) -> Outcome<Option<ResetPasswordRequest>> {
    let dql = "SELECT t FROM Bolt\\Entity\\ResetPasswordRequest t WHERE t.user = :user \
               ORDER BY t.requestedAt DESC";
    one(&query(manager, dql, vec![("user", user.value())]))
}

/// `removeRequests()`: all requests of a user.
pub fn remove_of(manager: &Manager, user: &User) -> Outcome<()> {
    let dql = "DELETE Bolt\\Entity\\ResetPasswordRequest t WHERE t.user = :user";
    execute(manager, dql, vec![("user", user.value())])
}

/// `removeExpiredResetPasswordRequests()`: those that ended a week ago.
pub fn remove_expired(manager: &Manager) -> Outcome<()> {
    let now = DateTimeImmutable::now();
    let time = now.modify("-1 week").unwrap_or(now);
    let dql = "DELETE Bolt\\Entity\\ResetPasswordRequest t WHERE t.expiresAt <= :time";
    execute(manager, dql, vec![("time", Value::new_object(time))])
}

fn execute(manager: &Manager, dql: &str, parameters: Vec<(&str, Value)>) -> Outcome<()> {
    run_now(query(manager, dql, parameters).execute(None, None)).map(drop)
}
