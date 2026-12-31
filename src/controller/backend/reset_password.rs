//! Port of `src/Controller/Backend/ResetPasswordController.php`: a user who
//! forgot the password gets a link by mail to choose another one.

use std::sync::Arc;

use php2rs_compatibility_tools::value::{PhpArray, Value, php_array};
use php2rs_doctrine_orm::run_now::run_now;
use symfony_form::form_interface::FormRef;
use symfony_form::form_view::own_view_object;
use symfony_http_foundation::request::Request;
use symfony_http_foundation::request_stack::RequestHandle;
use symfony_http_foundation::session::session_interface::SessionInterface;
use symfony_http_kernel::controller::Parameter;
use symfony_http_kernel::controller_resolver::Class;
use symfony_http_kernel::exception::Throwable;
use symfony_mime::{Address, Email};
use symfony_twig_bridge::mime::templated_email::{TemplatedEmail, TemplatedEmailExt};

use crate::configuration::Config;
use crate::controller::backend::services;
use crate::controller::{
    BACKEND_ZONE, Page, action, add_flash, class as class_of, foundation, not_found,
    redirect_to_route, render, throwable,
};
use crate::entity::{Entity, Outcome, User};
use crate::form::reset_password::{ChangePasswordType, RequestType};
use crate::form::{handled, is_accepted, refused};
use crate::repository::{self, reset_password_request};
use crate::security::reset_password::{self, LIFETIME, Refusal, ResetToken};
use crate::services::Services;
use crate::site;
use crate::support::arr;
use crate::template_chooser::{ResetPage, for_reset_password};

/// The key of the session for the token in the link of the user.
const PUBLIC_TOKEN: &str = "ResetPasswordPublicToken";
/// The keys of the session that a new password removes.
const KEYS: [&str; 3] = [PUBLIC_TOKEN, "ResetPasswordCheckEmail", TOKEN];
/// The key of the session for the token that was sent.
const TOKEN: &str = "ResetPasswordToken";
/// The route of the page that asks for the address of the user.
const REQUEST_ROUTE: &str = "bolt_forgot_password_request";
/// The settings of the mail.
const SETTINGS: &str = "general/reset_password_settings";

pub(super) fn class() -> Class {
    let token = Parameter::new("token").with_default(Value::Null);
    class_of(
        "Bolt\\Controller\\Backend\\ResetPasswordController",
        Some(BACKEND_ZONE),
        vec![
            action("request", Vec::new(), |arguments| {
                request(&arguments.request()?)
            }),
            action("checkEmail", Vec::new(), |arguments| {
                check_email(&arguments.request()?)
            }),
            action("reset", vec![token], |arguments| {
                let token = arguments.optional_text(1);
                reset(&arguments.request()?, token.as_deref())
            }),
        ],
    )
}

fn session(request: &RequestHandle) -> Result<Arc<dyn SessionInterface>, Throwable> {
    request.with_mut(Request::get_session).map_err(foundation)
}

/// `$translator->trans()`.
fn translated(services: &Services, id: &str) -> Outcome<String> {
    let text = services
        .translator()
        .trans(Some(id.as_bytes()), &PhpArray::new(), None, None)?;
    Ok(text.to_string_lossy().into_owned())
}

/// The value of a field in a form.
fn field(form: &FormRef, name: &str) -> Result<String, Throwable> {
    let value = form.get(name).and_then(|field| field.get_data());
    let value = value.map_err(|error| refused(&error))?;
    Ok(arr::text(&value))
}

fn show(page: ResetPage, name: &str, form: &FormRef) -> Page {
    let view = form.create_view(None).map_err(|error| refused(&error))?;
    let templates = for_reset_password(page).map_err(throwable)?;
    render(&templates, php_array![name => own_view_object(&view)])
}

/// `request()`: asks for the address of the user.
fn request(request: &RequestHandle) -> Page {
    let services = services()?;
    let form = handled(&services, request, RequestType::CLASS, Value::Null)?;
    if is_accepted(&form)? {
        return send_link(request, &services, &field(&form, "email")?);
    }
    show(ResetPage::Request, "requestForm", &form)
}

/// `checkEmail()`. Nothing in Bolt puts the token in the session, so a user
/// always sees the page before this one, as in PHP.
fn check_email(request: &RequestHandle) -> Page {
    let token = session(request)?.get(TOKEN, Value::Null);
    if !token.map_err(foundation)?.is_truthy() {
        return redirect_to_route(REQUEST_ROUTE, PhpArray::new());
    }
    let templates = for_reset_password(ResetPage::CheckEmail).map_err(throwable)?;
    render(&templates, php_array!["tokenLifetime" => LIFETIME])
}

/// The message for a user who gets no link, or cannot use it.
fn add_refusal(
    request: &RequestHandle,
    services: &Services,
    refusal: Refusal,
) -> Result<(), Throwable> {
    let problem = translated(services, "reset_password.problem_with_request").map_err(throwable)?;
    let reason = translated(services, refusal.reason()).map_err(throwable)?;
    let message = problem.replacen("%s", &reason, 1);
    add_flash(request, "reset_password_error", &message)
}

/// `reset()`: lets the user of the link choose another password.
fn reset(request: &RequestHandle, token: Option<&str>) -> Page {
    let services = services()?;
    let session = session(request)?;
    if let Some(token) = token.filter(|token| !matches!(*token, "" | "0")) {
        // Not in the address, which scripts of others can read.
        let stored = session.set(PUBLIC_TOKEN, token.into());
        stored.map_err(foundation)?;
        return redirect_to_route("bolt_reset_password", PhpArray::new());
    }
    let token = session.get(PUBLIC_TOKEN, Value::Null).map_err(foundation)?;
    if token.is_null() {
        let message = translated(&services, "reset_password.no_token").map_err(throwable)?;
        return Err(not_found(&message));
    }
    let user = reset_password::user_of(&services, &arr::text(&token)).map_err(throwable)?;
    let user = match user {
        Ok(user) => user,
        Err(refusal) => {
            add_refusal(request, &services, refusal)?;
            return redirect_to_route(REQUEST_ROUTE, PhpArray::new());
        }
    };
    let form = handled(&services, request, ChangePasswordType::CLASS, Value::Null)?;
    if !is_accepted(&form)? {
        return show(ResetPage::Reset, "resetForm", &form);
    }
    change_password(&services, &user, &field(&form, "plainPassword")?).map_err(throwable)?;
    for key in KEYS {
        session.remove(key).map_err(foundation)?;
    }
    let message = translated(&services, "reset_password.reset_successful").map_err(throwable)?;
    add_flash(request, "reset_password_success", &message)?;
    redirect_to_route("bolt_login", PhpArray::new())
}

/// A link works one time, so it is removed before the password changes.
fn change_password(services: &Services, user: &User, password: &str) -> Outcome<()> {
    reset_password_request::remove_of(services.manager(), user)?;
    services.set_password(user, password)?;
    run_now(services.manager().flush())
}

/// `processSendingPasswordResetEmail()`. The answer is the same when no user
/// has the address.
fn send_link(request: &RequestHandle, services: &Services, address: &str) -> Page {
    let next = || redirect_to_route("bolt_check_email", PhpArray::new());
    let columns = vec![("email", address.into())];
    let user = repository::user::by_columns(services.manager(), columns).map_err(throwable)?;
    let Some(user) = user else {
        return next();
    };
    let site = site::current().map_err(throwable)?;
    let config = site.config();
    match reset_password::generate_token(services, &user).map_err(throwable)? {
        Ok(token) => {
            let address = user.read("email").map_err(throwable)?;
            let mail = reset_mail(config, &arr::text(&address), token);
            let mail = mail.map_err(|error| Arc::new(error) as Throwable)?;
            services.send(mail)?;
        }
        Err(refusal) => {
            let is_shown = config.get(&format!(
                "{SETTINGS}/show_already_requested_password_notice"
            ));
            if is_shown.is_some_and(|value| value.is_truthy()) {
                add_refusal(request, services, refusal)?;
            }
        }
    }
    next()
}

/// `buildResetEmail()`.
fn reset_mail(config: &Config, address: &str, token: ResetToken) -> symfony_mime::Result<Email> {
    let setting = |name: &str| config.text(&format!("{SETTINGS}/{name}"));
    let mut mail = TemplatedEmail::create(None, None);
    mail.from([Address::new(setting("mail_from"), setting("mail_name"))?])?
        .to([address])?
        .subject(setting("mail_subject"))?
        .html_template(Some(&setting("mail_template")))?
        .context(php_array![
            "resetToken" => Value::new_object(token),
            "tokenLifetime" => LIFETIME,
        ])?;
    Ok(mail)
}
