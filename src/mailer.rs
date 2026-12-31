//! The services of `config/packages/mailer.yaml`: sends mails that Twig
//! templates make.

#[expect(
    clippy::disallowed_types,
    reason = "Twig shares its environment in an Rc"
)]
use std::rc::Rc;
use std::sync::Arc;

use php2rs_compatibility_tools::value::{PhpArray, Thrown};
use symfony_event_dispatcher::EventDispatcher;
use symfony_http_kernel::exception::Throwable;
use symfony_mailer::event_listener::MessageListener;
use symfony_mailer::shared::SharedMessage;
use symfony_mailer::transport_factory::Transport;
use symfony_mailer::{Mailer, MailerInterface};
use symfony_mime::Email;
use symfony_mime::html_to_text_converter::DefaultHtmlToTextConverter;
use symfony_twig_bridge::mime::body_renderer::{BodyRenderer, TwigEnvironment};
use twig::{Environment, Error};

use crate::entity::Outcome;
use crate::events::subscribe;
use crate::templating;

/// The templates of the current request.
struct CurrentTemplates;

impl TwigEnvironment for CurrentTemplates {
    #[expect(
        clippy::disallowed_types,
        reason = "Twig shares its environment in an Rc"
    )]
    fn environment(&self) -> Result<Rc<Environment>, Error> {
        templating::get().ok_or_else(|| {
            let message = "There are no templates outside a request";
            Thrown::new("LogicException", message, 0).into()
        })
    }
}

/// Adds the listener that renders the templates of a mail.
pub(crate) fn register(dispatcher: &EventDispatcher) -> Outcome<()> {
    let templates = Arc::new(CurrentTemplates);
    // Bolt does not have the package `league/html-to-markdown`.
    let converter = Arc::new(DefaultHtmlToTextConverter);
    let renderer = BodyRenderer::new(templates, PhpArray::new(), Some(converter), None);
    let listener = MessageListener::new(None, Some(Arc::new(renderer)), &[])
        .map_err(|error| Thrown::new(error.class().name(), error.message(), 0))?;
    subscribe(dispatcher, Arc::new(listener))
}

/// Sends a mail with the transport `dsn`.
pub(crate) fn send(
    dsn: &str,
    dispatcher: Option<Arc<EventDispatcher>>,
    mail: Email,
) -> Result<(), Throwable> {
    let dispatcher = dispatcher.map(|dispatcher| dispatcher as Arc<_>);
    let transport = Transport::from_dsn(dsn, dispatcher, None);
    transport
        .and_then(|transport| Mailer::new(transport).send(&SharedMessage::new(mail), None))
        .map_err(|error| Arc::new(error) as Throwable)
}
