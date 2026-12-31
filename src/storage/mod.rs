//! Port of `src/Storage/*.php`: the content queries of the templates, such as
//! `{% setcontent pages = 'pages' where {status: 'published'} limit 3 %}`.

use php2rs_compatibility_tools::value::{PhpArray, Value};
use php2rs_doctrine_orm::run_now::run_now;

mod directives;
mod filter;
mod order;
mod select;
mod source;

use crate::doctrine::Manager;
use crate::entity::{Content, Entity, Outcome};
use crate::repository::Pager;
use crate::repository::pager::check_page;
use crate::site;
use crate::storage::directives::Directives;
use crate::storage::select::SelectQuery;
use crate::storage::source::Source;
use crate::support::arr;

/// Which records a query can find, and in which order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    /// `Query::getContent()`: all records.
    All,
    /// `FrontendQueryScope`: the published records, in the order of the
    /// content type.
    Frontend,
}

/// What a query found.
#[derive(Debug)]
pub enum Found {
    /// One record, or none.
    One(Option<Content>),
    /// A page of records.
    Many(Pager),
}

impl Found {
    /// The PHP value.
    pub fn into_value(self) -> Value {
        match self {
            Self::One(content) => content.as_ref().map_or(Value::Null, Entity::value),
            Self::Many(pager) => Value::new_object(pager),
        }
    }
}

/// A query that is ready to run.
pub struct ContentQuery {
    select: SelectQuery,
    directives: Directives,
}

impl ContentQuery {
    /// Makes a query from its text, such as `pages`, `(pages,entries)`,
    /// `page/about` or `entries/5`, and the parameters: the conditions, and
    /// directives such as `limit` and `order`.
    pub fn new(
        manager: &Manager,
        text: &str,
        parameters: &PhpArray,
        scope: Scope,
    ) -> Outcome<Self> {
        let site = site::current()?;
        let mut source = Source::parse(text, site.config())?;
        let (mut directives, mut conditions) = Directives::split(parameters);
        if let Some(limit) = source.limit.take() {
            directives.set("limit", limit);
        }
        if let Some((name, value)) = source.condition() {
            conditions.insert(name, value.into());
        }
        let mut select = SelectQuery::new(manager, &site, &source.content_types)?;
        select.set_parameters(&conditions)?;
        if scope == Scope::Frontend {
            let sort = arr::isset(select.definition(), "sort").map(arr::text);
            order::apply(&mut select, sort.as_deref().unwrap_or("-publishedAt"))?;
            if !select.parameter("status").is_some_and(Value::is_truthy) {
                select.set_parameter("status", "published".into())?;
            }
        }
        select.build()?;
        select.add_joins()?;
        directives.run(&mut select)?;
        Ok(Self { select, directives })
    }

    /// Runs the query for a page of a list: `setMaxPerPage()` and
    /// `setCurrentPage()` on its result.
    pub fn fetch_page(self, page: i64, per_page: i64) -> Outcome<Found> {
        if self.select.returns_single() {
            return self.fetch();
        }
        // PHP first makes the page that the request asks for.
        check_page(self.page()?, i64::MAX)?;
        let query = self.select.into_builder().get_query()?;
        Pager::new(query, page, per_page).map(Found::Many)
    }

    fn page(&self) -> Outcome<i64> {
        self.directives
            .page()
            .map_or_else(|| Ok(site::current()?.page()), Ok)
    }

    /// Runs the query.
    pub fn fetch(self) -> Outcome<Found> {
        let page = self.page()?;
        let returns_single = self.select.returns_single();
        let mut builder = self.select.into_builder();
        if returns_single {
            builder.set_max_results(Some(1))?;
            let found = run_now(builder.get_query()?.get_one_or_null_result(None))?;
            return Ok(Found::One(Content::of_value(&found)));
        }
        Pager::clamped(builder.get_query()?, page, self.directives.limit()).map(Found::Many)
    }

    /// The DQL of the query.
    pub fn dql(&self) -> Outcome<String> {
        self.select.builder().get_dql()
    }

    /// The parameters of the DQL.
    pub fn parameters(&self) -> PhpArray {
        let parameters = self.select.builder().get_parameters();
        let pairs = parameters
            .iter()
            .map(|parameter| (parameter.get_name(), parameter.get_value().clone()));
        PhpArray::from_iter(pairs)
    }

    /// The HTML that the directive `printquery` writes.
    pub fn printed(&self) -> &str {
        self.directives.printed()
    }
}

/// `Query::getContentForTwig()`: the public records for the text of a query,
/// and no records for an empty text.
pub fn content_for_twig(
    manager: &Manager,
    text: &str,
    parameters: &PhpArray,
) -> Outcome<(Found, String)> {
    if text.is_empty() || text == "0" {
        return Ok((Found::Many(Pager::empty()), String::new()));
    }
    let query = ContentQuery::new(manager, text, parameters, Scope::Frontend)?;
    let printed = query.printed().to_owned();
    Ok((query.fetch()?, printed))
}
