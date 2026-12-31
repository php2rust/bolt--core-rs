//! Port of `src/Event/Subscriber/AuthSubscriber.php` and
//! `UserLocaleSubscriber.php`, and of
//! `src/Security/TokenDeauthenticatedSubscriber.php`.

use std::sync::Arc;

use php2rs_compatibility_tools::php_array;
use php2rs_compatibility_tools::value::{Thrown, Value};
use symfony_event_dispatcher::EventDispatcher;
use symfony_http_foundation::exception::Error as FoundationError;
use symfony_http_foundation::request::Request;
use symfony_http_kernel::exception::to_thrown;
use symfony_security_core::authentication::token::TokenRef;
use symfony_security_core::authentication_events::AUTHENTICATION_SUCCESS;
use symfony_security_core::event::AuthenticationSuccessEvent;
use symfony_security_http::event::{LoginSuccessEvent, LogoutEvent, TokenDeauthenticatedEvent};

use crate::controller::throwable;
use crate::entity::{Entity, Outcome, User, dates};
use crate::events::{UserEvent, listen};
use crate::journal::{self, Level};
use crate::security::{user_agent, user_entity};
use crate::services::Services;

fn foundation(error: &FoundationError) -> Thrown {
    to_thrown(error)
}

fn user_of(token: &TokenRef) -> Option<User> {
    token.get_user().and_then(|user| user_entity(&user))
}

/// Registers the subscriber for the events of the whole site.
pub fn register_for_site(
    dispatcher: &EventDispatcher,
    services: &Arc<Services>,
) -> Outcome<()> {
    let own = Arc::clone(services);
    listen(
        dispatcher,
        UserEvent::ON_POST_SAVE,
        0,
        move |event: &mut UserEvent| {
            let user = event.user();
            let is_own = own
                .user()
                .is_some_and(|current| current.is_same(user));
            if is_own {
                set_backend_locale(&own, user).map_err(throwable)?;
            }
            Ok(())
        },
    )
}

/// Registers the subscribers for the events of a firewall.
pub(super) fn register(dispatcher: &EventDispatcher, services: &Arc<Services>) -> Outcome<()> {
    let own = Arc::clone(services);
    listen(
        dispatcher,
        AUTHENTICATION_SUCCESS,
        0,
        move |event: &mut AuthenticationSuccessEvent| {
            remember_sign_in(&own, event.get_authentication_token()).map_err(throwable)
        },
    )?;
    let own = Arc::clone(services);
    listen(
        dispatcher,
        LoginSuccessEvent::CLASS,
        0,
        move |event: &mut LoginSuccessEvent| match event
            .get_user()
            .ok()
            .and_then(|user| user_entity(&user))
        {
            Some(user) => set_backend_locale(&own, &user).map_err(throwable),
            None => Ok(()),
        },
    )?;
    let own = Arc::clone(services);
    listen(
        dispatcher,
        LogoutEvent::CLASS,
        0,
        move |event: &mut LogoutEvent| sign_out(&own, event).map_err(throwable),
    )?;
    let own = Arc::clone(services);
    listen(
        dispatcher,
        TokenDeauthenticatedEvent::CLASS,
        0,
        move |event: &mut TokenDeauthenticatedEvent| log_lost_token(&own, event).map_err(throwable),
    )
}

/// `AuthSubscriber::onAuthenticationSuccess()`: also each request with the
/// cookie of a remembered user comes here.
fn remember_sign_in(services: &Services, token: &TokenRef) -> Outcome<()> {
    let Some(user) = user_of(token) else {
        return Ok(());
    };
    let request = services.request();
    let address = request
        .with_mut(Request::get_client_ip)
        .map_err(|error| foundation(&error))?;
    let agent = request.with(|request| request.headers().get("User-Agent", None));
    let agent = agent.map_or_default(|agent| agent.to_string_lossy().into_owned());
    let session = request
        .with_mut(Request::get_session)
        .map_err(|error| foundation(&error))?;
    let lifetime = session
        .get_metadata_bag()
        .get_lifetime()
        .map_err(|error| foundation(&error))?;
    let id = user.start_session(
        address.map(|address| address.to_string_lossy().into_owned()),
        &user_agent::describe(&agent),
        dates::in_seconds(lifetime),
        services.manager(),
    )?;
    session
        .set("user_auth_token_id", id)
        .map_err(|error| foundation(&error))
}

/// `UserLocaleSubscriber`: the control panel is in the language of the user.
pub fn set_backend_locale(services: &Services, user: &User) -> Outcome<()> {
    let locale = user.locale()?;
    let locale = match locale {
        Some(locale) => locale,
        None => crate::site::current()?.default_locale().to_owned(),
    };
    let session = services
        .requests()
        .get_session()
        .map_err(|error| foundation(&error))?;
    session
        .set("_backend_locale", locale.into())
        .map_err(|error| foundation(&error))
}

/// `AuthSubscriber::onLogout()`.
fn sign_out(services: &Services, event: &LogoutEvent) -> Outcome<()> {
    let Some(user) = event.get_token().and_then(user_of) else {
        return Ok(());
    };
    let request = event.get_request();
    let session = request
        .with_mut(Request::get_session)
        .map_err(|error| foundation(&error))?;
    let token = session
        .get("user_auth_token_id", Value::Null)
        .map_err(|error| foundation(&error))?;
    let address = request
        .with_mut(Request::get_client_ip)
        .map_err(|error| foundation(&error))?;
    let context = php_array![
        "id" => user.id()?,
        "username" => user.identifier()?,
        "token_id" => token,
        "ip" => address.map_or(Value::Null, Value::String),
    ];
    journal::write(
        services,
        Level::Notice,
        "User '{username}' logged out (manually, auth_token: {token_id}, {ip})",
        context,
        ("Bolt\\Event\\Subscriber\\AuthSubscriber", "onLogout"),
    )?;
    session
        .invalidate(None)
        .map(drop)
        .map_err(|error| foundation(&error))
}

/// `TokenDeauthenticatedSubscriber`: the account changed since the sign-in.
fn log_lost_token(services: &Services, event: &TokenDeauthenticatedEvent) -> Outcome<()> {
    let name = event.get_original_token().get_user();
    let name = name.map_or_else(|| "unknown".to_owned(), |user| user.get_user_identifier());
    let request = event.get_request();
    let address = request
        .with_mut(Request::get_client_ip)
        .map_err(|error| foundation(&error))?;
    let agent = request.with(|request| request.headers().get("User-Agent", None));
    // PHP writes the address as the user agent, and no address.
    let context = php_array![
        "username" => name,
        "ip" => address.map_or(Value::Null, Value::String),
        "user_agent" => agent.map_or(Value::Null, Value::String),
    ];
    journal::write(
        services,
        Level::Notice,
        "User '{username}' had their token deauthenticated. (ip: {ip}; user agent: {user_agent})",
        context,
        (
            "Bolt\\Security\\TokenDeauthenticatedSubscriber",
            "onTokenDeauthenticated",
        ),
    )
}
