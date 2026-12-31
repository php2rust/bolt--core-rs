//! The part of `Pagerfanta\Pagerfanta` that Bolt and its themes use: one page
//! of the results of a query.

use std::fmt;

use php2rs_compatibility_tools::value::iteration::{PairsIterator, PhpIterator};
use php2rs_compatibility_tools::value::{Key, PhpArray, PhpObject, Thrown, Value};
use php2rs_doctrine_orm::query::Query;
use php2rs_doctrine_orm::run_now::run_now;
use php2rs_doctrine_orm::tools::pagination::Paginator;

use crate::entity::{Entity, Outcome};

/// The PHP class.
pub const CLASS: &str = "Pagerfanta\\Pagerfanta";

/// One page of results.
pub struct Pager {
    items: PhpArray,
    page: i64,
    per_page: i64,
    total: i64,
}

impl fmt::Debug for Pager {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Pager")
            .field("page", &self.page)
            .field("per_page", &self.per_page)
            .field("total", &self.total)
            .finish_non_exhaustive()
    }
}

impl Pager {
    /// Reads a page of the results of a query. A page after the last one is
    /// an exception, as in PHP.
    pub fn new(query: Query, page: i64, per_page: i64) -> Outcome<Self> {
        Self::read(query, page, per_page, Overflow::Error)
    }

    /// The same, but the last page for a number that is too high.
    pub fn clamped(query: Query, page: i64, per_page: i64) -> Outcome<Self> {
        Self::read(query, page, per_page, Overflow::LastPage)
    }

    /// The same, but a page after the last one is empty.
    pub fn unchecked(query: Query, page: i64, per_page: i64) -> Outcome<Self> {
        Self::read(query, page, per_page, Overflow::Empty)
    }

    fn read(query: Query, page: i64, per_page: i64, overflow: Overflow) -> Outcome<Self> {
        if per_page < 1 {
            return Err(error("LessThan1MaxPerPageException", "Max per page"));
        }
        // The limit of the query itself does not count for the number of
        // results.
        query.set_first_result(0);
        query.set_max_results(Some(per_page));
        let mut paginator = Paginator::new(query, true);
        paginator.set_use_output_walkers(Some(true));
        let total = run_now(paginator.count())?;
        let last = (total / per_page + i64::from(total % per_page != 0)).max(1);
        let page = match overflow {
            Overflow::LastPage => page.min(last),
            Overflow::Error | Overflow::Empty => page,
        };
        if !matches!(overflow, Overflow::Empty) {
            check_page(page, last)?;
        }
        paginator
            .get_query()
            .set_first_result((page - 1).saturating_mul(per_page));
        let items = run_now(paginator.get_iterator())?;
        Ok(Self {
            items,
            page,
            per_page,
            total,
        })
    }

    /// A part of the results that does not start at a page. `range` gets the
    /// number of all results and gives the first one and how many to read.
    pub fn window(query: Query, range: impl FnOnce(i64) -> (i64, i64)) -> Outcome<(PhpArray, i64)> {
        let mut paginator = Paginator::new(query, true);
        paginator.set_use_output_walkers(Some(true));
        let total = run_now(paginator.count())?;
        let (first, count) = range(total);
        if count == 0 {
            return Ok((PhpArray::new(), total));
        }
        paginator.get_query().set_first_result(first);
        paginator.get_query().set_max_results(Some(count));
        Ok((run_now(paginator.get_iterator())?, total))
    }

    /// A page of an array: `ArrayAdapter`.
    pub fn of_array(items: &PhpArray, page: i64, per_page: i64) -> Outcome<Self> {
        if per_page < 1 {
            return Err(error("LessThan1MaxPerPageException", "Max per page"));
        }
        let mut pager = Self {
            items: PhpArray::new(),
            page,
            per_page,
            total: i64::try_from(items.len()).unwrap_or(i64::MAX),
        };
        check_page(page, pager.pages())?;
        let count = |number: i64| usize::try_from(number).unwrap_or(usize::MAX);
        let entries = items
            .iter()
            .skip(count((page - 1).saturating_mul(per_page)))
            .take(count(per_page));
        for (key, value) in entries {
            match key {
                Key::Int(_) => drop(pager.items.push(value.clone())),
                Key::Str(_) => pager.items.insert(key.clone(), value.clone()),
            }
        }
        Ok(pager)
    }

    /// A page without results.
    pub fn empty() -> Self {
        Self {
            items: PhpArray::new(),
            page: 1,
            per_page: 10,
            total: 0,
        }
    }

    /// `getCurrentPageResults()`.
    pub const fn items(&self) -> &PhpArray {
        &self.items
    }

    /// The results of the page that are entities of the class of `T`.
    pub fn entities<T: Entity>(&self) -> Vec<T> {
        self.items.values().filter_map(T::of_value).collect()
    }

    /// `getNbResults()`: the number of all results.
    pub const fn total(&self) -> i64 {
        self.total
    }

    /// `getCurrentPage()`.
    pub const fn page(&self) -> i64 {
        self.page
    }

    /// `getMaxPerPage()`.
    pub const fn per_page(&self) -> i64 {
        self.per_page
    }

    /// `getNbPages()`: one page or more.
    pub fn pages(&self) -> i64 {
        let pages = self.total / self.per_page + i64::from(self.total % self.per_page != 0);
        pages.max(1)
    }

    fn call(&self, name: &str) -> Option<Value> {
        let offset = (self.page - 1) * self.per_page;
        let has_previous = self.page > 1;
        let has_next = self.page < self.pages();
        Some(match name.to_ascii_lowercase().as_str() {
            "getcurrentpageresults" => self.items.clone().into(),
            "getnbresults" | "count" => self.total.into(),
            "getnbpages" => self.pages().into(),
            "getcurrentpage" => self.page.into(),
            "getmaxperpage" => self.per_page.into(),
            "havetopaginate" => (self.total > self.per_page).into(),
            "haspreviouspage" => has_previous.into(),
            "hasnextpage" => has_next.into(),
            "getpreviouspage" if has_previous => (self.page - 1).into(),
            "getnextpage" if has_next => (self.page + 1).into(),
            "getcurrentpageoffsetstart" => (if self.total == 0 { 0 } else { offset + 1 }).into(),
            "getcurrentpageoffsetend" => (offset + self.per_page).min(self.total).into(),
            _ => return None,
        })
    }
}

/// `setCurrentPage()`: a page that does not exist is an exception.
/// Whether a list with `last` pages has this page.
pub fn check_page(page: i64, last: i64) -> Outcome<()> {
    if page < 1 {
        return Err(error("LessThan1CurrentPageException", "Current page"));
    }
    if page > last {
        return Err(Thrown::new(
            "Pagerfanta\\Exception\\OutOfRangeCurrentPageException",
            format!(
                "Page \"{page}\" does not exist. The currentPage must be inferior to \"{last}\""
            ),
            0,
        ));
    }
    Ok(())
}

/// What to do with the number of a page that does not exist.
#[derive(Clone, Copy)]
enum Overflow {
    Error,
    LastPage,
    Empty,
}

fn error(class: &str, name: &str) -> Thrown {
    Thrown::new(
        format!("Pagerfanta\\Exception\\{class}"),
        format!("{name} must be at least 1"),
        0,
    )
}

impl PhpObject for Pager {
    fn class(&self) -> &str {
        CLASS
    }

    fn properties(&self) -> PhpArray {
        PhpArray::new()
    }

    fn instance_of(&self, class: &str) -> bool {
        [
            CLASS,
            "Pagerfanta\\PagerfantaInterface",
            "Countable",
            "IteratorAggregate",
            "Traversable",
        ]
        .iter()
        .any(|known| known.eq_ignore_ascii_case(class))
    }

    fn call_method(&self, name: &str, _arguments: &[Value]) -> Option<Result<Value, Thrown>> {
        self.call(name).map(Ok)
    }

    fn methods(&self) -> Vec<String> {
        [
            "count",
            "getCurrentPage",
            "getCurrentPageOffsetEnd",
            "getCurrentPageOffsetStart",
            "getCurrentPageResults",
            "getMaxPerPage",
            "getNbPages",
            "getNbResults",
            "getNextPage",
            "getPreviousPage",
            "hasNextPage",
            "hasPreviousPage",
            "haveToPaginate",
        ]
        .map(str::to_owned)
        .to_vec()
    }

    fn php_count(&self) -> Option<Result<i64, Thrown>> {
        Some(Ok(self.total))
    }

    fn iterator(&self) -> Option<Result<Box<dyn PhpIterator>, Thrown>> {
        let pairs = self
            .items
            .iter()
            .map(|(key, value): (&Key, &Value)| (key.to_value(), value.clone()))
            .collect();
        Some(Ok(Box::new(PairsIterator::new(pairs))))
    }
}
