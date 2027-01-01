//! Port of `src/Event/Subscriber`, with the listeners of Symfony that a page
//! needs, in the order that `debug:event-dispatcher` shows.

use std::sync::Arc;

use php2rs_compatibility_tools::value::datetime::gmdate;
use php2rs_compatibility_tools::value::{Handle, PhpArray, Thrown, Value, clock};
use php2rs_doctrine_dbal::ParameterTypes;
use php2rs_doctrine_orm::exception::from_dbal;
use php2rs_doctrine_orm::run_now::run_now;
use symfony_event_dispatcher::{EventDispatcher, EventSubscriber};
use symfony_http_foundation::exception::Error as FoundationError;
use symfony_http_foundation::redirect_response::RedirectResponse;
use symfony_http_foundation::request::Request;
use symfony_http_foundation::request_stack::RequestHandle;
use symfony_http_foundation::session::session_factory::SessionFactory;
use symfony_http_foundation::session::session_factory_interface::SessionFactoryInterface;
use symfony_http_foundation::session::storage::native_session_storage_factory::NativeSessionStorageFactory;
use symfony_http_kernel::controller::ResponseHandle;
use symfony_http_kernel::controller_resolver::ClassRegistry;
use symfony_http_kernel::debug_handlers_listener::DebugHandlersListener;
use symfony_http_kernel::error_listener::ErrorListener;
use symfony_http_kernel::event::{ControllerEvent, ExceptionEvent, RequestEvent, ResponseEvent};
use symfony_http_kernel::exception::{HttpArgs, HttpException, Throwable, to_thrown};
use symfony_http_kernel::http_kernel::KernelEvents;
use symfony_http_kernel::locale_listener::LocaleListener;
use symfony_http_kernel::log::logger::{Logger, Output};
use symfony_http_kernel::response_listener::ResponseListener;
use symfony_http_kernel::router_listener::{Matcher, Options, RouterListener};
use symfony_http_kernel::session_listener::{
    AbstractSessionListener, SessionResult, SessionSource,
};
use symfony_http_kernel::validate_request_listener::ValidateRequestListener;
use symfony_routing::request_context::RequestContext;
use symfony_security_http::remember_me::ResponseListener as RememberMeResponseListener;
use symfony_web_link::event_listener::add_link_header_listener::AddLinkHeaderListener;

use crate::controller::{self, ASYNC_ZONE, BACKEND_ZONE, ERROR_ZONE, FRONTEND_ZONE, throwable};
use crate::editing::subscriber;
use crate::entity::Outcome;
use crate::events::{listen, subscribe};
use crate::extension::AddListeners;
use crate::kernel::{headers, session_options};
use crate::routing::RouteMatcher;
use crate::security::{self, SecurityOptions};
use crate::services::Services;
use crate::support::arr;
use crate::twig::page::REDIRECT;
use crate::widget::{Canonical, Header, MaintenanceMode, Snippet, Target, ZONE, Zone};
use crate::{mailer, site, templating};

/// What the listeners work with.
pub(super) struct Parts<'a> {
    pub(super) services: &'a Arc<Services>,
    pub(super) matcher: RouteMatcher,
    pub(super) context: Handle<RequestContext>,
    pub(super) classes: &'a Arc<ClassRegistry>,
    pub(super) default_locale: &'a str,
    pub(super) table_prefix: &'a str,
    pub(super) security: &'a SecurityOptions,
    /// The listeners of the extensions and of the site.
    pub(super) own: &'a [AddListeners],
}

/// The sessions of `framework.session`.
struct Sessions(SessionFactory);

impl SessionSource for Sessions {
    fn get_session(
        &self,
        _container: Option<&Arc<dyn psr_container::ContainerInterface>>,
    ) -> SessionResult {
        let session = self.0.create_session();
        session
            .map(Some)
            .map_err(|error| Arc::new(error) as Throwable)
    }
}

/// The header `Link` with the files that a page needs.
fn links(dispatcher: &EventDispatcher, services: &Arc<Services>) -> Outcome<()> {
    let services = Arc::clone(services);
    listen(
        dispatcher,
        KernelEvents::RESPONSE,
        50,
        move |event: &mut ResponseEvent| {
            if event.is_main_request() {
                let encore = services.encore();
                event
                    .get_request()
                    .with_mut(|request| encore.add_links(request));
            }
            Ok(())
        },
    )?;
    let headers = AddLinkHeaderListener::default();
    listen(
        dispatcher,
        KernelEvents::RESPONSE,
        0,
        move |event: &mut ResponseEvent| headers.on_kernel_response(event),
    )
}

/// Registers all listeners.
pub(super) fn register(dispatcher: &EventDispatcher, parts: &Parts<'_>) -> Outcome<()> {
    symfony(dispatcher, parts)?;
    widgets(dispatcher, parts.services)?;
    subscriber::register(dispatcher, parts.services)?;
    mailer::register(dispatcher)?;
    let classes = Arc::clone(parts.classes);
    listen(
        dispatcher,
        KernelEvents::REQUEST,
        31,
        move |event: &mut RequestEvent| {
            set_zone(event.get_request(), &classes);
            Ok(())
        },
    )?;
    let services = Arc::clone(parts.services);
    let prefix = parts.table_prefix.to_owned();
    listen(
        dispatcher,
        KernelEvents::REQUEST,
        30,
        move |_: &mut RequestEvent| {
            // As in PHP, an error does not stop the page.
            let _ = publish_timed(&services, &prefix);
            Ok(())
        },
    )?;
    let default_locale = parts.default_locale.to_owned();
    listen(
        dispatcher,
        KernelEvents::REQUEST,
        20,
        move |event: &mut RequestEvent| set_locale(event.get_request(), &default_locale),
    )?;
    let firewall = security::firewall(dispatcher, parts.services, &parts.matcher, parts.security)?;
    subscribe(dispatcher, firewall)?;
    security::register_for_site(dispatcher, parts.services)?;
    subscribe(dispatcher, Arc::new(RememberMeResponseListener))?;
    links(dispatcher, parts.services)?;
    let classes = Arc::clone(parts.classes);
    let services = Arc::clone(parts.services);
    listen(
        dispatcher,
        KernelEvents::CONTROLLER,
        0,
        move |event: &mut ControllerEvent| {
            check_maintenance(&event.get_request(), &classes, &services).map_err(throwable)
        },
    )?;
    listen(
        dispatcher,
        KernelEvents::EXCEPTION,
        -96,
        crate::api::answer::on_error,
    )?;
    listen(dispatcher, KernelEvents::EXCEPTION, 1024, redirect_page)?;
    listen(dispatcher, KernelEvents::EXCEPTION, 512, |event| {
        convert_page_errors(event);
        Ok(())
    })?;
    let mut own = parts.own.iter();
    own.try_for_each(|add| add(dispatcher, parts.services))
}

/// The listeners of Symfony.
fn symfony(dispatcher: &EventDispatcher, parts: &Parts<'_>) -> Outcome<()> {
    let requests = parts.services.requests();
    let storage = NativeSessionStorageFactory::new(session_options(), None, None, true);
    let sessions = SessionFactory::new(requests.clone(), Arc::new(storage), None, None);
    let session =
        AbstractSessionListener::with_source(Sessions(sessions), None, false, session_options());
    let router = RouterListener::new(
        Matcher::Request(Arc::new(parts.matcher.clone())),
        requests.clone(),
        Options {
            context: Some(parts.context.clone()),
            debug: false,
            ..Options::default()
        },
    )
    .map_err(|error| to_thrown(&*error))?;
    // The error pages of visitors, such as 404, have a lower level.
    let logger = Logger::new(Some("critical"), Output::ErrorLog, None, None, false, 0)
        .map_err(|error| Thrown::new("InvalidArgumentException", error.to_string(), 0))?;
    let show = format!("{}::showAction", controller::error::CLASS);
    let errors = ErrorListener::new(
        show.into(),
        Some(Arc::new(logger)),
        false,
        Vec::new(),
        Vec::new(),
    );
    let subscribers: [Arc<dyn EventSubscriber>; 7] = [
        Arc::new(DebugHandlersListener::new(None, None)),
        Arc::new(ValidateRequestListener),
        Arc::new(session),
        Arc::new(router),
        Arc::new(LocaleListener::new(
            requests.clone(),
            parts.default_locale,
            Some(Arc::new(parts.matcher.clone())),
            false,
            &PhpArray::new(),
        )),
        Arc::new(ResponseListener::new("UTF-8", false)),
        Arc::new(errors),
    ];
    for subscriber in subscribers {
        subscribe(dispatcher, subscriber)?;
    }
    Ok(())
}

/// `WidgetSubscriber` and `ProcessWidgetsQueueSubscriber`.
fn widgets(dispatcher: &EventDispatcher, services: &Arc<Services>) -> Outcome<()> {
    let own = Arc::clone(services);
    listen(
        dispatcher,
        KernelEvents::REQUEST,
        100,
        move |event: &mut RequestEvent| {
            if event.is_main_request() {
                register_widgets(&own).map_err(throwable)?;
            }
            Ok(())
        },
    )?;
    // `ExtensionSubscriber`: for each controller, so an error page has the
    // widgets of the extensions two times, as in PHP.
    let own = Arc::clone(services);
    listen(
        dispatcher,
        KernelEvents::CONTROLLER,
        0,
        move |_: &mut ControllerEvent| {
            let extensions = own.extensions().iter();
            for widget in extensions.filter_map(|extension| extension.widget) {
                own.widgets().register(widget());
            }
            own.initialize_extensions().map_err(throwable)
        },
    )?;
    let own = Arc::clone(services);
    listen(
        dispatcher,
        KernelEvents::RESPONSE,
        0,
        move |event: &mut ResponseEvent| {
            if !event.is_main_request() {
                return Ok(());
            }
            let zone = Zone::of_request(event.get_request());
            event.get_response().with_mut(|response| {
                headers::add(response)
                    .map_err(|error: FoundationError| Arc::new(error) as Throwable)?;
                let printed = own.take_printed();
                if !printed.is_empty() {
                    let mut page = printed;
                    page.extend_from_slice(
                        response.get_content().map_or(&[], |page| page.as_bytes()),
                    );
                    response
                        .set_content(Some(page.into()))
                        .map_err(|error| Arc::new(error) as Throwable)?;
                }
                match templating::get() {
                    Some(twig) => own
                        .widgets()
                        .process(&twig, zone, response)
                        .map_err(throwable),
                    None => Ok(()),
                }
            })
        },
    )
}

fn register_widgets(services: &Services) -> Outcome<()> {
    let site = site::current()?;
    let config = site.config();
    let widgets = services.widgets();
    if !config.is_on("general/omit_canonical_link") {
        widgets.register(Arc::new(Canonical));
    }
    if !config.is_on("general/headers/allow_floc") {
        widgets.register(Arc::new(Header::FLOC));
    }
    if config.is_on("general/headers/powered_by") {
        widgets.register(Arc::new(Header::BOLT));
    }
    if !config.is_on("general/omit_meta_generator_tag") {
        widgets.register(Arc::new(Snippet {
            html: "<meta name=\"generator\" content=\"Bolt\">".to_owned(),
            name: "Meta Generator tag snippet".to_owned(),
            target: Target::EndOfHead,
            zone: Zone::Frontend,
        }));
    }
    if is_in_maintenance()? {
        widgets.register(Arc::new(MaintenanceMode));
    }
    Ok(())
}

/// `$config->get('general/maintenance_mode', 'false')`: the site is also
/// closed when it does not have the setting.
fn is_in_maintenance() -> Outcome<bool> {
    let setting = site::current()?.config().get("general/maintenance_mode");
    Ok(setting.is_none_or(|setting| setting.is_truthy()))
}

/// `ZoneSubscriber::setZone()`.
fn set_zone(request: &RequestHandle, classes: &ClassRegistry) {
    if Zone::of_request(request) == Zone::Nowhere {
        let zone = determine_zone(request, classes);
        request.with_mut(|request| request.attributes_mut().set(ZONE, zone.name().into()));
    }
}

fn determine_zone(request: &RequestHandle, classes: &ClassRegistry) -> Zone {
    if request.with(Request::is_xml_http_request) {
        return Zone::Async;
    }
    let controller = request.with(|request| request.attributes().get("_controller", Value::Null));
    if !matches!(controller, Value::String(_)) {
        return Zone::Nowhere;
    }
    let controller = arr::text(&controller);
    let name = controller.split("::").next().unwrap_or_default();
    let Some(class) = classes.class(name.as_bytes()) else {
        return Zone::Nowhere;
    };
    [
        (BACKEND_ZONE, Zone::Backend),
        (FRONTEND_ZONE, Zone::Frontend),
        (ASYNC_ZONE, Zone::Async),
        (ERROR_ZONE, Zone::Error),
    ]
    .into_iter()
    .find(|(interface, _)| class.interfaces().iter().any(|held| held == interface))
    .map_or(Zone::Nowhere, |(_, zone)| zone)
}

/// `TimedPublishSubscriber`: publishes and depublishes the records with a
/// date that has passed.
fn publish_timed(services: &Services, prefix: &str) -> Outcome<()> {
    let connection = services.manager().get_connection();
    let (mut parameters, types) = (PhpArray::new(), ParameterTypes::new());
    let now = gmdate("Y-m-d H:i:s", clock::time());
    parameters.insert("now", now.into());
    for sql in [
        format!(
            "update {prefix}content SET status = 'published', published_at = :now \
             WHERE status = 'timed' AND published_at < :now"
        ),
        format!(
            "update {prefix}content SET status = 'held', depublished_at = :now \
             WHERE status = 'published' AND depublished_at < :now"
        ),
    ] {
        run_now(async {
            connection
                .execute_statement(&sql, &parameters, &types)
                .await
                .map_err(|error| from_dbal(&error))
        })?;
    }
    Ok(())
}

/// The language of the control panel for the user, `None` for a public page.
fn backend_locale(request: &RequestHandle) -> Result<Option<String>, Throwable> {
    if Zone::of_request(request) != Zone::Backend {
        return Ok(None);
    }
    let session = request.with_mut(Request::get_session);
    let locale = session.and_then(|session| session.get("_backend_locale", Value::Null));
    let locale = locale.map_err(|error| Arc::new(error) as Throwable)?;
    Ok((!locale.is_null()).then(|| arr::text(&locale)))
}

/// `LocaleSubscriber`.
fn set_locale(request: &RequestHandle, default_locale: &str) -> Result<(), Throwable> {
    let given = request.with(|request| {
        [request.attributes().all(), request.query().all()]
            .into_iter()
            .find_map(|bag| arr::isset(bag, "_locale").cloned())
    });
    let locale = match given {
        Some(locale) => {
            let session = request.with_mut(Request::get_session);
            session
                .and_then(|session| session.set("_locale", locale.clone()))
                .map_err(|error| Arc::new(error) as Throwable)?;
            arr::text(&locale)
        }
        None => backend_locale(request)?.unwrap_or_else(|| default_locale.to_owned()),
    };
    controller::set_locale(request, &locale).map_err(throwable)
}

/// `MaintenanceModeSubscriber`: a visitor cannot see a public page while the
/// site is in maintenance.
fn check_maintenance(
    request: &RequestHandle,
    classes: &ClassRegistry,
    services: &Services,
) -> Outcome<()> {
    let is_closed = determine_zone(request, classes) == Zone::Frontend
        && is_in_maintenance()?
        && !services.is_granted("maintenance-mode", &Value::Null)?;
    if is_closed {
        let message = "Service Unavailable (Maintenance Mode)";
        let error = HttpException::new(503, HttpArgs::message(message));
        return Err(to_thrown(&*error.throwable()));
    }
    Ok(())
}

/// Answers with the redirect that `redirect()` in a template asks for.
fn redirect_page(event: &mut ExceptionEvent) -> Result<(), Throwable> {
    let thrown = to_thrown(&**event.get_throwable());
    let mut errors = std::iter::successors(Some(&thrown), |error| error.previous.as_deref());
    if let Some(asked) = errors.find(|error| error.class == REDIRECT) {
        let address = asked.message.to_string_lossy();
        let answer = RedirectResponse::new(&*address, 302, [("", ""); 0]);
        let answer = answer.map_err(|error| Arc::new(error) as Throwable)?;
        event.set_response(ResponseHandle::new(answer.into()));
    }
    Ok(())
}

/// The listeners of `PagerfantaBundle`: a page that a list does not have is
/// not found.
fn convert_page_errors(event: &mut ExceptionEvent) {
    let thrown = to_thrown(&**event.get_throwable());
    let is_page = [
        "LessThan1CurrentPageException",
        "OutOfRangeCurrentPageException",
        "LessThan1MaxPerPageException",
    ]
    .iter()
    .any(|name| thrown.class == format!("Pagerfanta\\Exception\\{name}"));
    if is_page {
        let mut arguments = HttpArgs::message("Page Not Found");
        arguments.previous = Some(Arc::clone(event.get_throwable()));
        event.set_throwable(HttpException::not_found(arguments).throwable());
    }
}
