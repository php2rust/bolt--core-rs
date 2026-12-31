//! Port of `DashboardController.php`, `ListingController.php` and
//! `MenuPageController.php` in `src/Controller/Backend`: the lists of records.

use php2rs_compatibility_tools::php_array;
use php2rs_compatibility_tools::value::{PhpArray, Value, ops};
use symfony_http_foundation::request_stack::RequestHandle;
use symfony_http_kernel::controller::Parameter;
use symfony_http_kernel::controller_resolver::Class;

use crate::configuration::content::content_type;
use crate::controller::backend::{deny_access_unless_granted, page, services};
use crate::controller::{
    BACKEND_ZONE, Page, action, class as class_of, clean_parameter, page_number, parameter,
    redirect_to_route, throwable,
};
use crate::entity::{Content, Outcome};
use crate::excerpt::without_tags;
use crate::repository::Pager;
use crate::security::voters::content;
use crate::site;
use crate::storage::{ContentQuery, Found, Scope};
use crate::support::arr;
use crate::support::collection::{CONTENT_TYPE, Collection};
use crate::support::str::ucfirst;

pub(super) fn classes() -> [Class; 3] {
    let class = |name: &str, method| {
        let name = format!("Bolt\\Controller\\Backend\\{name}Controller");
        class_of(&name, Some(BACKEND_ZONE), vec![method])
    };
    let index = action("index", Vec::new(), |arguments| {
        dashboard(&arguments.request()?)
    });
    let name = Parameter::new("contentType").with_default("".into());
    let overview = action("overview", vec![name], |arguments| {
        overview(&arguments.request()?, &arguments.text(1))
    });
    let menu_page = action("menuPage", vec![Parameter::new("slug")], |arguments| {
        menu_page(&arguments.text(1))
    });
    [
        class("Dashboard", index),
        class("Listing", overview),
        class("MenuPage", menu_page),
    ]
}

/// What a list shows when the request does not say it.
struct Listing<'a> {
    content_types: &'a str,
    per_page: i64,
    order: Value,
}

impl Listing<'_> {
    /// `createPagerParams()`.
    fn parameters(&self, request: &RequestHandle) -> Outcome<PhpArray> {
        let mut parameters = php_array!["status" => "!unknown", "returnmultiple" => true];
        let text = |name| clean_parameter(request, name);
        let is_given =
            |name| parameter(request, name).is_some_and(|value: Value| value.is_truthy());
        let order = if is_given("sortBy") {
            text("sortBy")?.map_or(Value::Null, Value::from)
        } else {
            self.order.clone()
        };
        parameters.insert("order", order);
        if is_given("filter") {
            let key = parameter(request, "filterKey")
                .map_or_else(|| "anyField".to_owned(), |key| arr::text(&key));
            let filter = text("filter")?.unwrap_or_default();
            parameters.insert(key, format!("%{filter}%").into());
        }
        if is_given("taxonomy") {
            let taxonomy = text("taxonomy")?.unwrap_or_default();
            let mut parts = taxonomy.split('=');
            let name = parts.next().unwrap_or_default();
            parameters.insert(name, parts.next().map_or(Value::Null, Value::from));
        }
        Ok(parameters)
    }

    /// The page `number` of the list, `Err` with the number of the last page
    /// when there is no such page.
    fn page(&self, request: &RequestHandle, number: i64) -> Outcome<Result<Pager, i64>> {
        let services = site::current()?.services()?;
        let parameters = self.parameters(request)?;
        let page = |number| -> Outcome<Pager> {
            let scope = Scope::Frontend;
            let query =
                ContentQuery::new(services.manager(), self.content_types, &parameters, scope)?;
            Ok(match query.fetch_page(number, self.per_page)? {
                Found::Many(pager) => pager,
                Found::One(_) => Pager::empty(),
            })
        };
        let first = page(1)?;
        if number > first.pages() {
            return Ok(Err(first.pages()));
        }
        if number == 1 {
            return Ok(Ok(first));
        }
        page(number).map(Ok)
    }
}

/// `DashboardController::index()`: the latest records.
fn dashboard(request: &RequestHandle) -> Page {
    deny_access_unless_granted("dashboard", &Value::Null)?;
    let found = latest(request).map_err(throwable)?;
    let Some((records, filter)) = found else {
        return redirect_to_route("bolt_dashboard", PhpArray::new());
    };
    let parameters = php_array![
        "records" => Value::new_object(records),
        "filter_value" => without_tags(&filter),
    ];
    page("@bolt/pages/dashboard.html.twig", parameters)
}

fn latest(request: &RequestHandle) -> Outcome<Option<(Pager, String)>> {
    let site = site::current()?;
    let config = site.config();
    let per_page = config.get("general/records_per_page");
    let number = parameter(request, "page").map_or(1, |page| ops::to_int(&page));
    let shown = site.section("contenttypes");
    let shown: Vec<String> = shown
        .iter()
        .filter(|(_, definition)| {
            let definition = arr::cast(definition);
            arr::isset(&definition, "show_on_dashboard").is_some_and(Value::is_truthy)
        })
        .map(|(name, _)| arr::key_text(name))
        .collect();
    let listing = Listing {
        content_types: &shown.join(","),
        per_page: per_page.map_or(10, |number| ops::to_int(&number)),
        order: "-modifiedAt".into(),
    };
    let filter = clean_parameter(request, "filter")?.unwrap_or_default();
    let records = listing.page(request, number)?;
    Ok(records.ok().map(|records| (records, filter)))
}

/// `ListingController::overview()`: the records of one content type.
fn overview(request: &RequestHandle, name: &str) -> Page {
    let site = site::current().map_err(throwable)?;
    let definition = content_type(name, &site.section("contenttypes"));
    let object = Collection::value(CONTENT_TYPE, definition.clone());
    deny_access_unless_granted(content::MENU_LISTING, &object)?;
    let part = |name| arr::isset(&definition, name).cloned().unwrap_or_default();
    let listing = Listing {
        content_types: name,
        per_page: ops::to_int(&part("records_per_page")),
        order: part("order"),
    };
    let number = page_number(request).map_err(throwable)?;
    let records = match listing.page(request, number).map_err(throwable)? {
        Ok(records) => records,
        Err(last) => {
            let parameters = php_array!["contentType" => name, "page" => last];
            return redirect_to_route("bolt_content_overview", parameters);
        }
    };
    if matches!(part("singleton"), Value::Bool(true)) {
        let Some(record) = records.entities::<Content>().into_iter().next() else {
            return redirect_to_route("bolt_content_new", php_array!["contentType" => name]);
        };
        let id = record.id().map_err(throwable)?;
        let parameters = php_array!["id" => id.map_or(Value::Null, Value::from)];
        return redirect_to_route("bolt_content_edit", parameters);
    }
    let parameters = choices(request).map_err(throwable)?;
    let own = php_array!["contentType" => object, "records" => Value::new_object(records)];
    page(
        "@bolt/content/listing.html.twig",
        PhpArray::merge(&[&own, &parameters]),
    )
}

/// What the user chose in the form next to the list.
fn choices(request: &RequestHandle) -> Outcome<PhpArray> {
    let text = |name| -> Outcome<Value> {
        Ok(clean_parameter(request, name)?.map_or(Value::Null, Value::from))
    };
    let taxonomy = clean_parameter(request, "taxonomy")?.unwrap_or_default();
    let mut parts = taxonomy.split('=');
    Ok(php_array![
        "sortBy" => text("sortBy")?,
        "filterValue" => text("filter")?,
        "taxonomyName" => parts.next().unwrap_or_default(),
        "taxonomyValue" => parts.next().unwrap_or_default(),
        "filterKey" => text("filterKey")?,
    ])
}

/// `MenuPageController::menuPage()`: the items of one menu.
fn menu_page(slug: &str) -> Page {
    services()?;
    let parameters = php_array![
        "title" => ucfirst(slug),
        "slug" => slug,
        "subtitle" => "To show a number of different things, on one page",
    ];
    page("@bolt/pages/menupage.html.twig", parameters)
}
