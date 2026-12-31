//! Port of `src/Repository/UserRepository.php`.

use php2rs_compatibility_tools::value::{Thrown, Value};

use crate::doctrine::Manager;
use crate::entity::{Outcome, User};
use crate::repository::{all, one, query};

/// The columns that the list of users can be searched in.
const COLUMNS: [&str; 6] = ["id", "displayName", "username", "roles", "email", "lastIp"];

/// `find()`.
pub fn by_id(manager: &Manager, id: i64) -> Outcome<Option<User>> {
    let dql = "SELECT user FROM Bolt\\Entity\\User user WHERE user.id = :id";
    one(&query(manager, dql, vec![("id", id.into())]))
}

/// `findOneByUsername()`.
pub fn by_username(manager: &Manager, username: &str) -> Outcome<Option<User>> {
    let dql = "SELECT user FROM Bolt\\Entity\\User user WHERE user.username = :username";
    one(&query(manager, dql, vec![("username", username.into())]))
}

/// `findOneByCredentials()`: by the address of the user, or by the name.
pub fn by_credentials(manager: &Manager, username: &str) -> Outcome<Option<User>> {
    let column = if username.contains('@') {
        "email"
    } else {
        "username"
    };
    let dql = format!(
        "SELECT user FROM Bolt\\Entity\\User user WHERE LOWER(user.{column}) = LOWER(:username)"
    );
    one(&query(manager, &dql, vec![("username", username.into())]))
}

/// `findUsers()`: `order` is the name of a column, with a `-` before it for
/// the other direction.
pub fn search(manager: &Manager, like: &str, order: &str) -> Outcome<Vec<User>> {
    let mut dql = "SELECT user FROM Bolt\\Entity\\User user".to_owned();
    let mut parameters: Vec<(&str, Value)> = Vec::new();
    if !like.is_empty() {
        let conditions = COLUMNS.map(|column| format!("user.{column} LIKE :{column}"));
        dql.push_str(" WHERE ");
        dql.push_str(&conditions.join(" OR "));
        parameters.extend(COLUMNS.map(|column| (column, like.into())));
    }
    let (order, direction) = order
        .strip_prefix('-')
        .map_or((order, "ASC"), |order| (order, "DESC"));
    if !order.chars().all(|c| c.is_ascii_alphanumeric()) {
        let message = format!("There is no column \"{order}\"");
        return Err(Thrown::new(
            "Doctrine\\ORM\\Query\\QueryException",
            message,
            0,
        ));
    }
    dql = format!("{dql} ORDER BY user.{order} {direction}");
    all(&query(manager, &dql, parameters))
}

/// `findBy([], ['username' => 'ASC'], $limit)`.
pub fn first(manager: &Manager, limit: i64) -> Outcome<Vec<User>> {
    let dql = "SELECT user FROM Bolt\\Entity\\User user ORDER BY user.username ASC";
    let query = query(manager, dql, Vec::new());
    query.set_max_results(Some(limit));
    all(&query)
}

/// `getFirstAdminUser()`.
pub fn first_admin(manager: &Manager) -> Outcome<Option<User>> {
    let dql = "SELECT user FROM Bolt\\Entity\\User user WHERE user.roles LIKE :admin";
    one(&query(manager, dql, vec![("admin", "%ROLE_ADMIN%".into())]))
}

/// `findOneBy()`: the user with these values in these columns.
pub fn by_columns(manager: &Manager, values: Vec<(&str, Value)>) -> Outcome<Option<User>> {
    let mut dql = "SELECT user FROM Bolt\\Entity\\User user".to_owned();
    let conditions: Vec<String> = values
        .iter()
        .filter(|(column, _)| COLUMNS.contains(column))
        .map(|(column, _)| format!("user.{column} = :{column}"))
        .collect();
    if !conditions.is_empty() {
        dql.push_str(" WHERE ");
        dql.push_str(&conditions.join(" AND "));
    }
    one(&query(manager, &dql, values))
}
