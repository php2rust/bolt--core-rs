//! Port of `src/Repository/ContentRepository.php`.

use php2rs_compatibility_tools::value::{PhpArray, Value, json, ops};
use php2rs_doctrine_orm::run_now::run_now;

use crate::doctrine::Manager;
use crate::doctrine::dialect::Dialect;
use crate::entity::{Content, Entity, Outcome, User, status};
use crate::repository::relation::Visibility;
use crate::repository::{Pager, all, one, query};
use crate::support::arr;
use crate::support::str::clean_whitespace;

/// The columns that a list can be sorted by.
const COLUMNS: [&str; 8] = [
    "id",
    "author",
    "contentType",
    "status",
    "createdAt",
    "modifiedAt",
    "publishedAt",
    "depublishedAt",
];

/// Which page of a list, and how long a page is.
#[derive(Clone, Copy, Debug)]
pub struct Page {
    /// The number, from 1.
    pub number: i64,
    /// The number of records on a page.
    pub size: i64,
}

fn published(visibility: Visibility, dql: &mut String, parameters: &mut Vec<(&str, Value)>) {
    if visibility == Visibility::Published {
        dql.push_str(" AND content.status = :status");
        parameters.push(("status", status::PUBLISHED.into()));
    }
}

/// `findForTaxonomy()`: the records that have the word `slug` of a taxonomy.
pub fn for_taxonomy(
    manager: &Manager,
    page: Page,
    taxonomy: &PhpArray,
    slug: &str,
    visibility: Visibility,
) -> Outcome<Pager> {
    let mut dql = "SELECT content, a, t FROM Bolt\\Entity\\Content content \
                   INNER JOIN content.author a INNER JOIN content.taxonomies t \
                   WHERE t.type = :taxonomyslug AND t.slug = :slug"
        .to_owned();
    let mut parameters = vec![
        ("taxonomyslug", arr::text_of(taxonomy, "slug").into()),
        ("slug", slug.into()),
    ];
    published(visibility, &mut dql, &mut parameters);
    let (column, direction) = sort_by(&arr::text_of(taxonomy, "sort"));
    if COLUMNS.contains(&column.as_str()) {
        dql = format!("{dql} ORDER BY content.{column} {direction}");
    }
    Pager::new(query(manager, &dql, parameters), page.number, page.size)
}

/// `createSortBy()`: the name and the direction in a setting such as
/// `-publishedAt` or `title DESC`.
pub fn sort_by(order: &str) -> (String, &'static str) {
    if let Some(order) = order.strip_prefix('-') {
        (order.to_owned(), "DESC")
    } else if order.contains(" DESC") {
        (order.replace(" DESC", ""), "DESC")
    } else {
        (order.replace(" ASC", ""), "ASC")
    }
}

/// `findLatest()`: the records of these content types that were changed last.
pub fn latest(manager: &Manager, content_types: &[String], page: Page) -> Outcome<Pager> {
    let dql = "SELECT content, a FROM Bolt\\Entity\\Content content \
               LEFT JOIN content.author a WHERE content.contentType IN (:cts) \
               ORDER BY content.modifiedAt DESC";
    let parameters = vec![("cts", list(content_types))];
    Pager::new(query(manager, dql, parameters), page.number, page.size)
}

fn list(texts: &[String]) -> Value {
    PhpArray::list(texts.iter().map(|text| text.as_str().into())).into()
}

/// A text that is another one after a record is made, changed or deleted.
pub fn state(manager: &Manager) -> Outcome<String> {
    let dql = "SELECT COUNT(content.id), MAX(content.id), MAX(content.modifiedAt), \
               MAX(content.publishedAt), MAX(content.depublishedAt) \
               FROM Bolt\\Entity\\Content content";
    let query = query(manager, dql, Vec::new());
    let rows = run_now(query.get_scalar_result())?;
    let row = arr::cast(&rows).values().next().map_or_default(arr::cast);
    Ok(arr::implode(" ", &row))
}

/// `searchNaive()`: the records with a field that has the words of `term` in
/// their order.
pub fn search(
    manager: &Manager,
    term: &str,
    page: Page,
    content_types: &[String],
    visibility: Visibility,
) -> Outcome<Pager> {
    let value = Dialect::of(&**manager).first_text("t.value");
    let dql = format!(
        "SELECT DISTINCT content.id FROM Bolt\\Entity\\Content content \
         INNER JOIN content.fields f INNER JOIN f.translations t WHERE {value} LIKE :search"
    );
    let term = format!("%{}%", encoded(&clean_whitespace(term).replace(' ', "%")));
    let found = query(manager, &dql, vec![("search", term.into())]);
    let ids = run_now(found.get_single_column_result())?;
    let mut dql = "SELECT content, a FROM Bolt\\Entity\\Content content \
                   LEFT JOIN content.author a WHERE content.contentType IN (:cts) \
                   AND content.id IN (:ids)"
        .to_owned();
    let mut parameters = vec![("cts", list(content_types)), ("ids", ids)];
    published(visibility, &mut dql, &mut parameters);
    dql.push_str(" ORDER BY content.modifiedAt DESC");
    Pager::new(query(manager, &dql, parameters), page.number, page.size)
}

/// The term as the JSON in the database has it, with `addslashes()`.
fn encoded(term: &str) -> String {
    let json = json::encode(&term.into(), json::JSON_UNESCAPED_UNICODE, 512)
        .ok()
        .and_then(|encoded| encoded.json)
        .unwrap_or_default();
    let json = json.trim_matches('"');
    let mut escaped = String::with_capacity(json.len());
    for c in json.chars() {
        if matches!(c, '\'' | '"' | '\\') {
            escaped.push('\\');
        }
        escaped.push(c);
    }
    escaped
}

/// `findOneById()`.
pub fn by_id(manager: &Manager, id: i64) -> Outcome<Option<Content>> {
    let dql = "SELECT content FROM Bolt\\Entity\\Content content WHERE content.id = :id";
    one(&query(manager, dql, vec![("id", id.into())]))
}

/// `findAll()`.
pub fn everything(manager: &Manager) -> Outcome<Vec<Content>> {
    let dql = "SELECT content FROM Bolt\\Entity\\Content content";
    all(&query(manager, dql, Vec::new()))
}

/// `findBy(['author' => $user])`.
pub fn by_author(manager: &Manager, author: &User) -> Outcome<Vec<Content>> {
    let dql = "SELECT content FROM Bolt\\Entity\\Content content WHERE content.author = :author";
    all(&query(manager, dql, vec![("author", author.value())]))
}

/// `findBy(['id' => $ids])`.
pub fn by_ids(manager: &Manager, ids: Vec<Value>) -> Outcome<Vec<Content>> {
    let dql = "SELECT content FROM Bolt\\Entity\\Content content WHERE content.id IN (:ids)";
    let ids = Value::from(PhpArray::list(ids));
    all(&query(manager, dql, vec![("ids", ids)]))
}

/// `findOneBy()`: the record of a content type with this number.
pub fn of_type_by_id(manager: &Manager, content_type: &str, id: i64) -> Outcome<Option<Content>> {
    let dql = "SELECT content FROM Bolt\\Entity\\Content content WHERE content.id = :id";
    in_type(
        manager,
        dql.to_owned(),
        vec![("id", id.into())],
        Some(content_type),
    )
}

/// `findOneBy()`: a record of a content type.
pub fn first_of_type(manager: &Manager, content_type: &str) -> Outcome<Option<Content>> {
    let dql = "SELECT content FROM Bolt\\Entity\\Content content WHERE content.contentType = :ct";
    one(&query(manager, dql, vec![("ct", content_type.into())]))
}

/// `findOneBySlug()`: `content_type` is the slug of one content type, or
/// `None` for all.
pub fn by_slug(
    manager: &Manager,
    slug: &str,
    content_type: Option<&str>,
) -> Outcome<Option<Content>> {
    let value = Dialect::of(&**manager).first_text("translations.value");
    let dql = format!(
        "SELECT content FROM Bolt\\Entity\\Content content \
         INNER JOIN content.fields field \
         INNER JOIN Bolt\\Entity\\Field\\SlugField slug WITH field.id = slug.id \
         INNER JOIN field.translations translations WHERE {value} = :slug"
    );
    in_type(manager, dql, vec![("slug", slug.into())], content_type)
}

/// `findOneByFieldValue()`.
pub fn by_field_value(
    manager: &Manager,
    name: &str,
    value: &str,
    content_type: Option<&str>,
) -> Outcome<Option<Content>> {
    let text = Dialect::of(&**manager).first_text("translation.value");
    let dql = format!(
        "SELECT content FROM Bolt\\Entity\\Content content \
         INNER JOIN content.fields field INNER JOIN field.translations translation \
         WHERE {text} = :value AND field.name = :name"
    );
    let parameters = vec![("value", value.into()), ("name", name.into())];
    in_type(manager, dql, parameters, content_type)
}

fn in_type(
    manager: &Manager,
    mut dql: String,
    mut parameters: Vec<(&str, Value)>,
    content_type: Option<&str>,
) -> Outcome<Option<Content>> {
    if let Some(content_type) = content_type {
        dql.push_str(" AND content.contentType = :ct");
        parameters.push(("ct", content_type.into()));
    }
    one(&query(manager, &dql, parameters))
}

/// Which neighbour of a record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Neighbour {
    /// The next one.
    Next,
    /// The one before.
    Previous,
}

/// `findAdjacentBy()`: the public record next to the one that has `value` in
/// `column`. `None` for a column that records do not have.
pub fn adjacent(
    manager: &Manager,
    column: &str,
    neighbour: Neighbour,
    value: Value,
    content_type: Option<&str>,
) -> Outcome<Option<Content>> {
    if !COLUMNS.contains(&column) {
        return Ok(None);
    }
    let (operator, direction) = match neighbour {
        Neighbour::Next => (">", "ASC"),
        Neighbour::Previous => ("<", "DESC"),
    };
    let mut dql = format!(
        "SELECT content, a FROM Bolt\\Entity\\Content content INNER JOIN content.author a \
         WHERE content.{column} {operator} :value AND content.status = :status"
    );
    let mut parameters = vec![("value", value), ("status", status::PUBLISHED.into())];
    if let Some(content_type) = content_type {
        dql.push_str(" AND content.contentType = :contentType");
        parameters.push(("contentType", content_type.into()));
    }
    dql = format!("{dql} ORDER BY content.{column} {direction}");
    one(&query(manager, &dql, parameters))
}

/// `ListFormatHelper::fixOrder()`: the column and the direction for the
/// setting `order`.
fn stored_order(order: &str) -> (&'static str, &'static str) {
    let (name, direction) = sort_by(order);
    let column = match name.to_lowercase().as_str() {
        "id" => "id",
        "content_type" => "contentType",
        "status" => "status",
        "created" | "createdat" | "created_at" | "datecreated" => "createdAt",
        "modified" | "modifiedat" | "modified_at" | "datechanged" => "modifiedAt",
        "published" | "publishedat" | "published_at" | "datepublish" => "publishedAt",
        "list_format" => "listFormat",
        _ => "title",
    };
    (column, direction)
}

/// `ListFormatHelper::getSelect()` and `getRelated()`: the records as the
/// entries of a list, with the texts that the database has.
pub fn stored_formats(
    manager: &Manager,
    content_types: &[String],
    order: &str,
    limit: i64,
) -> Outcome<PhpArray> {
    let (column, direction) = stored_order(order);
    let dql = format!(
        "SELECT content.id AS key, content.listFormat AS value \
         FROM Bolt\\Entity\\Content content WHERE content.contentType IN (:cts) \
         ORDER BY content.{column} {direction}"
    );
    let query = query(manager, &dql, vec![("cts", list(content_types))]);
    query.set_max_results(Some(limit));
    run_now(query.get_array_result()).map(|rows| arr::cast(&rows))
}

/// `ListFormatHelper::clearColumns()`: forgets the stored titles.
pub fn clear_formats(manager: &Manager) -> Outcome<()> {
    let dql =
        "UPDATE Bolt\\Entity\\Content content SET content.title = '', content.listFormat = ''";
    let query = query(manager, dql, Vec::new());
    run_now(query.execute(None, None)).map(|_| ())
}

/// The condition for the records without a stored title.
const WITHOUT_FORMAT: &str = "Bolt\\Entity\\Content content \
    WHERE content.title = '' OR content.title IS NULL OR content.listFormat = ''";

/// The number of records without a stored title.
pub fn count_without_format(manager: &Manager) -> Outcome<i64> {
    let dql = format!("SELECT COUNT(content.id) FROM {WITHOUT_FORMAT}");
    let query = query(manager, &dql, Vec::new());
    run_now(query.get_single_scalar_result()).map(|count| ops::to_int(&count))
}

/// `ListFormatHelper::updateColumns()`: stores the titles of `limit` records.
/// Gives how many times it wrote to the database before the last time.
pub fn update_formats(manager: &Manager, limit: i64) -> Outcome<usize> {
    const RECORDS_PER_STEP: usize = 21;
    let dql = format!("SELECT content FROM {WITHOUT_FORMAT}");
    let query = query(manager, &dql, Vec::new());
    query.set_max_results(Some(limit));
    let records: Vec<Content> = all(&query)?;
    for step in records.chunks(RECORDS_PER_STEP) {
        for record in step {
            record.set_list_format()?;
            manager.persist(record.object())?;
        }
        run_now(manager.flush())?;
    }
    Ok(records.len() / RECORDS_PER_STEP)
}
