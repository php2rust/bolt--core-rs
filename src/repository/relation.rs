//! Port of `src/Repository/RelationRepository.php`.

use php2rs_compatibility_tools::value::Value;
use php2rs_doctrine_orm::query::Query;

use crate::doctrine::Manager;
use crate::entity::{Content, Entity, Outcome, Relation, status};
use crate::repository::{all, one, query};

/// Which side of a relation a record is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    /// The relations of the record to others.
    From,
    /// The relations of others to the record.
    To,
    /// Both.
    Both,
}

/// Which records a query can find.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Visibility {
    /// Only the records that a visitor can read.
    Published,
    /// All records.
    All,
}

const SELECT: &str = "SELECT r, cfrom, cto FROM Bolt\\Entity\\Relation r \
                      INNER JOIN r.fromContent cfrom INNER JOIN r.toContent cto WHERE ";

/// `buildRelationQuery()`.
fn relations(
    manager: &Manager,
    content: &Content,
    name: Option<&str>,
    visibility: Visibility,
    direction: Direction,
) -> Query {
    let mut parameters: Vec<(&str, Value)> = vec![("from", content.value())];
    let mut dql = SELECT.to_owned();
    if visibility == Visibility::Published {
        dql.push_str("cto.status = :status AND cfrom.status = :status AND ");
        parameters.push(("status", status::PUBLISHED.into()));
    }
    let (from, to) = if let Some(name) = name {
        parameters.push(("name", name.into()));
        (
            "(cto.contentType = :name AND r.fromContent = :from)",
            "(cfrom.contentType = :name AND r.toContent = :from)",
        )
    } else {
        ("r.fromContent = :from", "r.toContent = :from")
    };
    match direction {
        Direction::From => dql.push_str(from),
        Direction::To => dql.push_str(to),
        Direction::Both => dql = format!("{dql}({to} OR {from})"),
    }
    dql.push_str(" ORDER BY r.position ASC");
    query(manager, &dql, parameters)
}

/// `findRelations()`: the relations of a record, to the content type `name`
/// or to all.
pub fn of_content(
    manager: &Manager,
    content: &Content,
    name: Option<&str>,
    limit: Option<i64>,
    visibility: Visibility,
    direction: Direction,
) -> Outcome<Vec<Relation>> {
    if content.id()?.is_none() {
        return Ok(Vec::new());
    }
    let query = relations(manager, content, name, visibility, direction);
    query.set_max_results(limit);
    all(&query)
}

/// `findFirstRelation()`.
pub fn first_of_content(
    manager: &Manager,
    content: &Content,
    name: Option<&str>,
    visibility: Visibility,
) -> Outcome<Option<Relation>> {
    one(&relations(
        manager,
        content,
        name,
        visibility,
        Direction::Both,
    ))
}

/// `findRelation()`: the relation between two records.
pub fn between(manager: &Manager, from: &Content, to: &Content) -> Outcome<Option<Relation>> {
    let dql = format!(
        "{SELECT}(r.fromContent = :from AND r.toContent = :to) \
         OR (r.fromContent = :to AND r.toContent = :from) ORDER BY r.position DESC"
    );
    let parameters = vec![("from", from.value()), ("to", to.value())];
    one(&query(manager, &dql, parameters))
}
