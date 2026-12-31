//! Port of `src/Controller/Frontend`: the public pages.

use php2rs_compatibility_tools::php_array;
use php2rs_compatibility_tools::value::numeric::is_numeric;
use php2rs_compatibility_tools::value::{PhpArray, Thrown, Value, ops};
use symfony_http_foundation::request::Request;
use symfony_http_foundation::request_stack::RequestHandle;
use symfony_http_kernel::controller::Parameter;
use symfony_http_kernel::controller_resolver::{ClassRegistry, DeclarationError, Method};
use symfony_http_kernel::exception::Throwable;
use symfony_twig_bridge::service::thrown;
use twig::runtime::Context;

use crate::canonical::Link;
use crate::configuration::content::{content_type, taxonomy_type};
use crate::controller::backend::content_edit::{dispatch, form_data, record as record_of};
use crate::controller::backend::{deny_access_unless_granted, services};
use crate::controller::{
    Arguments, FRONTEND_ZONE, Page, action, class, clean_parameter, forward, foundation, not_found,
    page_number, parameter, redirect_to_route, render, set_locale, throwable, validate_csrf,
};
use crate::editing::Editor;
use crate::entity::{Content, Entity, Outcome, status};
use crate::events::ContentEvent;
use crate::repository::Pager;
use crate::repository::content::{self as contents, Page as PageOf};
use crate::repository::relation::Visibility;
use crate::security::voters::content as voters;
use crate::storage::{ContentQuery, Found, Scope};
use crate::support::arr;
use crate::support::collection::{CONTENT_TYPE, Collection, TAXONOMY_TYPE};
use crate::{presentation, site, template_chooser as chooser, templating};

const LISTING: &str = "Bolt\\Controller\\Frontend\\ListingController";
const DETAIL: &str = "Bolt\\Controller\\Frontend\\DetailController";

pub(super) fn declare(classes: &mut ClassRegistry) -> Result<(), DeclarationError> {
    let optional = |name: &str| Parameter::new(name).nullable().with_default(Value::Null);
    let zone = Some(FRONTEND_ZONE);
    let record = action(
        "record",
        vec![
            Parameter::new("slugOrId"),
            optional("contentTypeSlug"),
            Parameter::new("requirePublished").with_default(Value::Bool(true)),
            optional("_locale"),
        ],
        |arguments| {
            record(
                &arguments.request()?,
                &arguments.text(1),
                &arguments.text(2),
                arguments.value(3).is_truthy(),
                arguments.optional_text(4).as_deref(),
            )
        },
    );
    classes.declare_class(class(DETAIL, zone, vec![record]))?;
    let page = |name: &str, method: Method| {
        let name = format!("Bolt\\Controller\\Frontend\\{name}Controller");
        class(&name, zone, vec![method])
    };
    let homepage = action("homepage", Vec::new(), |arguments| {
        homepage(&arguments.request()?)
    });
    classes.declare_class(page("Homepage", homepage))?;
    let previews = vec![
        action("preview", vec![Parameter::new("id")], |arguments| {
            preview(&arguments.request()?, record_of(arguments)?)
        }),
        action(
            "previewThroughGet",
            vec![Parameter::new("id")],
            |arguments| {
                let id = arguments.value(1).clone();
                redirect_to_route("bolt_content_edit", php_array!["id" => id])
            },
        ),
    ];
    let name = "Bolt\\Controller\\Frontend\\PreviewController";
    classes.declare_class(class(name, zone, previews))?;
    let listing = action(
        "listing",
        vec![Parameter::new("contentTypeSlug"), optional("_locale")],
        listing,
    );
    classes.declare_class(page("Listing", listing))?;
    let search = action("search", Vec::new(), |arguments| {
        search(&arguments.request()?)
    });
    classes.declare_class(page("Search", search))?;
    let taxonomy = action(
        "listing",
        vec![Parameter::new("taxonomyslug"), Parameter::new("slug")],
        taxonomy,
    );
    classes.declare_class(page("Taxonomy", taxonomy))?;
    let template = action(
        "template",
        vec![Parameter::new("templateName")],
        |arguments| render(&[arguments.text(1)], Context::new()),
    );
    classes.declare_class(page("Template", template))
}

/// `PreviewController::preview()`: the page of a record with the values of the
/// editor, which are not stored.
fn preview(request: &RequestHandle, record: Content) -> Page {
    validate_csrf(request, "editrecord")?;
    let services = services()?;
    let apply = || {
        let site = site::current()?;
        let editor = Editor {
            manager: services.manager(),
            site: &site,
        };
        editor.apply(&record, &form_data(request))
    };
    apply().map_err(throwable)?;
    deny_access_unless_granted(voters::VIEW, &record.value())?;
    dispatch(&services, &record, ContentEvent::ON_PREVIEW)?;
    render_single(request, Some(record), false, Vec::new())
}

/// `DetailController::record()`: the page of one record.
pub fn record(
    request: &RequestHandle,
    slug_or_id: &str,
    content_type_slug: &str,
    require_published: bool,
    locale: Option<&str>,
) -> Page {
    let make = || -> Outcome<(Option<Content>, bool)> {
        let site = site::current()?;
        if locale.is_none() && clean_parameter(request, "_locale")?.is_none() {
            set_locale(request, site.default_locale())?;
        }
        let services = site.services()?;
        let manager = services.manager();
        let definition = content_type(content_type_slug, &site.section("contenttypes"));
        let own_slug = arr::text_of(&definition, "slug");
        let mut record = contents::by_slug(manager, slug_or_id, Some(&own_slug))?;
        let number = Value::from(slug_or_id);
        if record.is_none() && is_numeric(slug_or_id.as_bytes()) {
            record = contents::by_id(manager, ops::to_int(&number))?;
        }
        let Some(record) = record else {
            return Ok((None, require_published));
        };
        presentation::set_canonical(&record, None)?;
        let secret = parameter(request, "secret")
            .as_ref()
            .map_or_default(arr::text);
        let id = record.id()?.map_or_default(|id| id.to_string());
        let is_preview = secret == services.secret_for(&id)?;
        Ok((Some(record), require_published && !is_preview))
    };
    let (record, require_published) = make().map_err(throwable)?;
    render_single(request, record, require_published, Vec::new())
}

/// `renderSingle()`.
fn render_single(
    request: &RequestHandle,
    record: Option<Content>,
    require_published: bool,
    templates: Vec<String>,
) -> Page {
    let Some(record) = record else {
        return Err(not_found("Content not found"));
    };
    if require_published && record.status().map_err(throwable)? != status::PUBLISHED {
        return Err(not_found("Content is not published"));
    }
    let Some(definition) = record.definition().map_err(throwable)? else {
        return Err(not_found("Content definition could not be found"));
    };
    let is_viewless = matches!(arr::isset(&definition, "viewless"), Some(Value::Bool(true)));
    if is_viewless && require_published {
        return Err(not_found("Content is not viewable"));
    }
    if !has_locale(request, &definition).map_err(throwable)? {
        return redirect_to_default_locale(request);
    }
    let slug = record.content_type_singular_slug().map_err(throwable)?;
    let mut context = Context::new();
    context.insert("record", record.value());
    context.insert(slug, record.value());
    add_global("record", record.value())?;
    let templates = if templates.is_empty() {
        chooser::for_record(&record).map_err(throwable)?
    } else {
        templates
    };
    render(&templates, context)
}

/// `$twig->addGlobal()`.
fn add_global(name: &str, value: Value) -> Result<(), Throwable> {
    if let Some(environment) = templating::get() {
        let added = environment.add_global(name, value);
        added.map_err(|error| throwable(thrown(&error)))?;
    }
    Ok(())
}

/// `validLocaleForContentType()`.
fn has_locale(request: &RequestHandle, definition: &PhpArray) -> Outcome<bool> {
    let locale = request.with(Request::get_locale);
    let locale = locale.to_string_lossy();
    if arr::is_empty(definition, "locales") {
        return Ok(locale == site::current()?.default_locale());
    }
    let locales = arr::isset(definition, "locales").map_or_default(arr::cast);
    Ok(locales.values().any(|held| arr::text(held) == locale))
}

/// `redirectToDefaultLocale()`.
fn redirect_to_default_locale(request: &RequestHandle) -> Page {
    let site = site::current().map_err(throwable)?;
    let locale = Value::from(site.default_locale());
    let session = request.with_mut(Request::get_session).map_err(foundation)?;
    session.set("_locale", locale.clone()).map_err(foundation)?;
    let mut parameters = parameter(request, "_route_params")
        .as_ref()
        .map_or_default(arr::cast);
    if arr::isset(&parameters, "_locale").is_some() {
        parameters.insert("_locale", locale);
    }
    let route = parameter(request, "_route")
        .as_ref()
        .map_or_default(arr::text);
    redirect_to_route(&route, parameters)
}

/// `HomepageController::homepage()`.
fn homepage(request: &RequestHandle) -> Page {
    let site = site::current().map_err(throwable)?;
    let config = site.config();
    let setting = config.get("theme/homepage").filter(Value::is_truthy);
    let setting = setting.or_else(|| config.get("general/homepage"));
    let templates = chooser::for_homepage().map_err(throwable)?;
    let Some(setting) = setting.filter(|setting| !setting.is_null()) else {
        return render(&templates, Context::new());
    };
    let homepage = arr::text(&setting);
    let mut parts = homepage.split('/');
    let name = parts.next().unwrap_or_default();
    let id = parts.next();
    let Some(definition) = config.content_type(name) else {
        let message =
            format!("Homepage is set to `{homepage}`, but that ContentType is not defined");
        return Err(throwable(Thrown::new("Exception", message, 0)));
    };
    if id.is_none() && arr::is_empty(definition, "singleton") {
        let mut path = request.with(|request| request.query().all().clone());
        let locale = request.with(Request::get_locale);
        path.insert("contentTypeSlug", homepage.into());
        path.insert("_locale", Value::String(locale));
        return forward(request, &format!("{LISTING}::listing"), path);
    }
    let make = || {
        let services = site.services()?;
        let id = ops::to_int(&id.unwrap_or("1").into());
        let slug = arr::text_of(definition, "slug");
        let found = contents::of_type_by_id(services.manager(), &slug, id)?;
        match found {
            Some(record) => Ok(Some(record)),
            None => contents::first_of_type(services.manager(), name),
        }
    };
    let record = make().map_err(throwable)?;
    render_single(request, record, false, templates)
}

/// The names in the query that a list takes as conditions, besides the fields
/// and the taxonomies.
const LISTING_PARAMETERS: [&str; 9] = [
    "order", "earliest", "latest", "offset", "page", "random", "author", "anyField", "anything",
];

/// `parseQueryParams()`.
fn query_parameters(request: &RequestHandle, definition: &PhpArray) -> Outcome<PhpArray> {
    let site = site::current()?;
    let config = site.config();
    let order = arr::isset(definition, "order")
        .cloned()
        .unwrap_or(Value::Null);
    let mut parameters = PhpArray::new();
    if matches!(
        config.get("general/query_search/enable"),
        Some(Value::Bool(false))
    ) {
        parameters.insert("order", order);
        parameters.insert("status", status::PUBLISHED.into());
        return Ok(parameters);
    }
    let part = |name| arr::isset(definition, name).map_or_default(arr::cast);
    let (fields, taxonomies) = (part("fields"), part("taxonomy"));
    let query = request.with(|request| request.query().all().clone());
    for (key, value) in &query {
        let mut name = arr::key_text(key);
        let mut value = match value {
            Value::Array(values) => values
                .first()
                .map_or(Value::Bool(false), |(_, value)| value.clone()),
            value => value.clone(),
        };
        if name.ends_with("--like") {
            value = format!("%{}%", ops::to_string(&value)?.to_string_lossy()).into();
            name.truncate(name.len() - "--like".len());
        }
        let is_allowed = arr::isset(&fields, &name).is_some()
            || taxonomies.values().any(|held| arr::text(held) == name)
            || LISTING_PARAMETERS.contains(&name.as_str());
        if is_allowed {
            parameters.insert(name, value);
        }
    }
    if parameters.get_bytes(b"order").is_none() {
        parameters.insert("order", order);
    }
    parameters.insert("status", status::PUBLISHED.into());
    if config.is_on("general/query_search/ignore_empty") {
        let is_empty = |value: &Value| matches!(value, Value::String(text) if matches!(text.as_bytes(), b"" | b"%%"));
        parameters = parameters
            .iter()
            .filter(|(_, value)| !is_empty(value))
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect();
    }
    Ok(parameters)
}

/// `ListingController::listing()`: the records of a content type.
fn listing(arguments: &Arguments<'_>) -> Page {
    let request = &arguments.request()?;
    let slug = arguments.text(1);
    let site = site::current().map_err(throwable)?;
    let has_locale_parameter = !arguments.value(2).is_null()
        || clean_parameter(request, "_locale")
            .map_err(throwable)?
            .is_some();
    if !has_locale_parameter {
        set_locale(request, site.default_locale()).map_err(throwable)?;
    }
    let definition = content_type(&slug, &site.section("contenttypes"));
    if matches!(
        arr::isset(&definition, "viewless_listing"),
        Some(Value::Bool(true))
    ) {
        return Err(not_found("Content is not viewable"));
    }
    if !has_locale(request, &definition).map_err(throwable)? {
        return redirect_to_default_locale(request);
    }
    let parameters = query_parameters(request, &definition).map_err(throwable)?;
    let fetch = || {
        let per_page = arr::isset(&definition, "listing_records").map_or(0, ops::to_int);
        let services = site.services()?;
        ContentQuery::new(services.manager(), &slug, &parameters, Scope::All)?
            .fetch_page(page_number(request)?, per_page)
    };
    let records = match fetch().map_err(throwable)? {
        Found::One(Some(content)) => return forward_to_record(request, &content),
        Found::One(None) => Pager::empty(),
        Found::Many(records) => records,
    };
    let own_slug = arr::text_of(&definition, "slug");
    let mut link = PhpArray::new();
    link.insert("contentTypeSlug", own_slug.as_str().into());
    link.insert("_locale", Value::String(request.with(Request::get_locale)));
    let link = Link {
        route: "listing_locale".to_owned(),
        parameters: PhpArray::merge(&[&link, &parameters]),
    };
    let services = site.services().map_err(throwable)?;
    services.set_canonical(link).map_err(throwable)?;
    let templates = chooser::for_listing(&definition).map_err(throwable)?;
    let records = Value::new_object(records);
    add_global("records", records.clone())?;
    let mut context = Context::new();
    context.insert("records", records.clone());
    context.insert(own_slug, records);
    context.insert("contenttype", Collection::value(CONTENT_TYPE, definition));
    render(&templates, context)
}

/// The "list" of a singleton is the page of its record.
fn forward_to_record(request: &RequestHandle, content: &Content) -> Page {
    let mut path = request.with(|request| request.attributes().all().clone());
    let id = content.id().map_err(throwable)?;
    path.insert("slugOrId", id.map_or(Value::Null, Value::from));
    forward(request, &format!("{DETAIL}::record"), path)
}

/// `SearchController::search()`.
fn search(request: &RequestHandle) -> Page {
    let make = || -> Outcome<Context> {
        let site = site::current()?;
        let mut term = None;
        for name in ["searchTerm", "search", "q"] {
            if term.is_none() {
                term = clean_parameter(request, name)?;
            }
        }
        let term = term.unwrap_or_default();
        let records = if term.is_empty() {
            Pager::empty()
        } else {
            let page = PageOf {
                number: page_number(request)?,
                size: ops::to_int(
                    &site
                        .config()
                        .get("general/search_results_records")
                        .unwrap_or(Value::Null),
                ),
            };
            let types: Vec<String> = site
                .section("contenttypes")
                .values()
                .map(arr::cast)
                .filter(|definition| !arr::is_empty(definition, "searchable"))
                .map(|definition| arr::text_of(&definition, "slug"))
                .collect();
            let services = site.services()?;
            contents::search(
                services.manager(),
                &term,
                page,
                &types,
                Visibility::Published,
            )?
        };
        let mut context = Context::new();
        context.insert("searchTerm", term.as_str().into());
        context.insert("search", term.into());
        context.insert("records", Value::new_object(records));
        Ok(context)
    };
    let context = make().map_err(throwable)?;
    render(&chooser::for_search().map_err(throwable)?, context)
}

/// `TaxonomyController::listing()`: the records with a word of a taxonomy.
fn taxonomy(arguments: &Arguments<'_>) -> Page {
    let request = &arguments.request()?;
    let slug = arguments.text(2);
    let site = site::current().map_err(throwable)?;
    let definition = taxonomy_type(&arguments.text(1), &site.section("taxonomies"));
    let make = || -> Outcome<Context> {
        let per_page = match arr::isset(&definition, "listing_records") {
            Some(per_page) => ops::to_int(per_page),
            None => ops::to_int(
                &site
                    .config()
                    .get("general/listing_records")
                    .unwrap_or(Value::Null),
            ),
        };
        let page = PageOf {
            number: page_number(request)?,
            size: per_page,
        };
        let services = site.services()?;
        let records = contents::for_taxonomy(
            services.manager(),
            page,
            &definition,
            &slug,
            Visibility::Published,
        )?;
        let mut parameters = PhpArray::new();
        parameters.insert("taxonomyslug", arr::text_of(&definition, "slug").into());
        parameters.insert("_locale", Value::String(request.with(Request::get_locale)));
        parameters.insert("slug", slug.as_str().into());
        services.set_canonical(Link {
            route: "taxonomy_locale".to_owned(),
            parameters,
        })?;
        let mut context = Context::new();
        context.insert("records", Value::new_object(records));
        context.insert(
            "taxonomy",
            Collection::value(TAXONOMY_TYPE, definition.clone()),
        );
        context.insert("slug", slug.as_str().into());
        Ok(context)
    };
    let context = make().map_err(throwable)?;
    render(
        &chooser::for_taxonomy(&definition).map_err(throwable)?,
        context,
    )
}
