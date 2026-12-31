//! Port of `src/Security/LoginFormAuthenticator.php` and
//! `AuthenticationEntryPointRedirector.php`: the sign-in with the form.

use std::sync::Arc;

use php2rs_compatibility_tools::value::{PhpArray, Value};
use symfony_http_foundation::redirect_response::RedirectResponse;
use symfony_http_foundation::request::Request;
use symfony_http_foundation::request_stack::RequestHandle;
use symfony_http_foundation::response::Response;
use symfony_http_foundation::session::session_interface::SessionInterface;
use symfony_http_kernel::controller::ResponseHandle;
use symfony_http_kernel::exception::Throwable;
use symfony_security_core::Error;
use symfony_security_core::authentication::token::TokenRef;
use symfony_security_core::user::user_interface::UserRef;
use symfony_security_http::authentication::authenticator_manager::AuthenticatorInterface;
use symfony_security_http::authenticator::abstract_authenticator;
use symfony_security_http::authenticator::passport::Passport;
use symfony_security_http::authenticator::passport::badge::csrf_token_badge::CsrfTokenBadge;
use symfony_security_http::authenticator::passport::badge::remember_me_badge::RememberMeBadge;
use symfony_security_http::authenticator::passport::badge::user_badge::UserBadge;
use symfony_security_http::authenticator::passport::credentials::password_credentials::PasswordCredentials;
use symfony_security_http::entry_point::AuthenticationEntryPointInterface;
use symfony_security_http::exception_object::ExceptionObject;
use symfony_security_http::http_utils::HttpUtils;
use symfony_security_http::security_request_attributes::SecurityRequestAttributes;

use crate::controller::{foundation, parameter, throwable};
use crate::repository;
use crate::routing::Target;
use crate::security::entity_user;
use crate::services::Services;
use crate::support::arr;

/// The route of the form.
const LOGIN_ROUTE: &str = "bolt_login";

/// `LoginFormAuthenticator`.
pub(super) struct LoginFormAuthenticator {
    pub(super) services: Arc<Services>,
    pub(super) http_utils: Arc<HttpUtils>,
}

fn security(error: Error) -> Throwable {
    Arc::new(error)
}

/// The session. It must not be read while the request is borrowed, because
/// its first use looks at the request.
fn session(request: &RequestHandle) -> Result<Arc<dyn SessionInterface>, Throwable> {
    request.with_mut(Request::get_session).map_err(foundation)
}

/// The address of a route without parameters.
fn path(services: &Services, route: &str) -> Result<String, Throwable> {
    services
        .urls()
        .generate(route, PhpArray::new(), Target::Path)
        .map_err(|error| Arc::new(error) as Throwable)
}

fn redirect_to_form(services: &Services) -> Result<Response, Throwable> {
    let url = path(services, LOGIN_ROUTE)?;
    RedirectResponse::new(url, 302, [("", ""); 0])
        .map(Response::from)
        .map_err(foundation)
}

impl LoginFormAuthenticator {
    /// Finds a user by the name or by the mail address.
    fn find(&self, identifier: &str) -> Result<Option<UserRef>, Error> {
        let user = repository::user::by_credentials(self.services.manager(), identifier);
        let user = user.map_err(Error::thrown)?;
        Ok(user.map(|user| entity_user(&user)))
    }

    /// The page after the sign-in, when the user did not ask for one.
    fn first_page(&self, request: &RequestHandle) -> Result<String, Throwable> {
        let target = parameter(request, "_target_path").filter(Value::is_truthy);
        if let Some(target) = target {
            return Ok(arr::text(&target));
        }
        let can_see = self.services.is_granted("dashboard", &Value::Null);
        let route = if can_see.map_err(throwable)? {
            "bolt_dashboard"
        } else {
            "homepage"
        };
        path(&self.services, route)
    }
}

impl AuthenticatorInterface for LoginFormAuthenticator {
    fn class(&self) -> &'static str {
        "Bolt\\Security\\LoginFormAuthenticator"
    }

    fn supports(&self, request: &RequestHandle) -> Result<Option<bool>, Throwable> {
        request.with_mut(|request| {
            let route = request.attributes().get("_route", Value::Null);
            let is_post = request.is_method("POST").map_err(foundation)?;
            Ok(Some(arr::text(&route) == LOGIN_ROUTE && is_post))
        })
    }

    fn authenticate(&self, request: &RequestHandle) -> Result<Passport, Throwable> {
        let form = request.with(|request| request.request().all_of("login"));
        let form = form.map_err(foundation)?;
        let field = |name| arr::text_of(&form, name);
        let username = field("username");
        session(request)?
            .set(
                SecurityRequestAttributes::LAST_USERNAME,
                username.as_str().into(),
            )
            .map_err(foundation)?;
        let services = Arc::clone(&self.services);
        let http_utils = Arc::clone(&self.http_utils);
        let finder = Self {
            services,
            http_utils,
        };
        let badge = UserBadge::with_loader(&username, move |name, _| finder.find(name));
        let password = PasswordCredentials::new(field("password"));
        let token = CsrfTokenBadge::new("login_csrf_token", Some(field("_token")));
        let remember = RememberMeBadge::new(PhpArray::new());
        let badges: Vec<_> = vec![Arc::new(token) as _, Arc::new(remember) as _];
        Ok(Passport::new(badge.map_err(security)?, password, badges))
    }

    fn create_token(
        &self,
        passport: &mut Passport,
        firewall_name: &str,
    ) -> Result<TokenRef, Throwable> {
        abstract_authenticator::create_token(passport, firewall_name)
    }

    fn on_authentication_success(
        &self,
        request: &RequestHandle,
        _token: &TokenRef,
        firewall_name: &str,
    ) -> Result<Option<ResponseHandle>, Throwable> {
        let first_page = self.first_page(request)?;
        let key = format!("_security.{firewall_name}.target_path");
        let target = session(request)?
            .get(&key, first_page.into())
            .map_err(foundation)?;
        let target = arr::text(&target);
        let response = request.with_mut(|request| {
            let utils = &self.http_utils;
            utils.create_redirect_response(request, target.as_bytes(), 302)
        });
        response.map(|response| Some(ResponseHandle::new(response.into())))
    }

    fn on_authentication_failure(
        &self,
        request: &RequestHandle,
        exception: &Error,
    ) -> Result<Option<ResponseHandle>, Throwable> {
        if request.with(|request| request.has_session(false)) {
            session(request)?
                .set(
                    SecurityRequestAttributes::AUTHENTICATION_ERROR,
                    ExceptionObject::value(exception.clone()),
                )
                .map_err(foundation)?;
        }
        redirect_to_form(&self.services).map(|response| Some(ResponseHandle::new(response)))
    }
}

/// `AuthenticationEntryPointRedirector`: a visitor who may not see a page goes
/// to the form.
pub(super) struct EntryPoint(pub(super) Arc<Services>);

impl AuthenticationEntryPointInterface for EntryPoint {
    fn start(
        &self,
        request: &RequestHandle,
        _error: Option<&Error>,
    ) -> Result<Response, Throwable> {
        let message = "You have to login in order to access this page.";
        crate::controller::add_flash(request, "warning", message)?;
        redirect_to_form(&self.0)
    }
}
