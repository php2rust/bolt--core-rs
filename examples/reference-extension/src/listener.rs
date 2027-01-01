//! Port of `src/EventListener.php`: a comment at the end of the public pages.

use std::sync::Arc;

use bolt::entity::Outcome;
use bolt::events::listen;
use bolt::services::Services;
use bolt::widget::Zone;
use symfony_event_dispatcher::EventDispatcher;
use symfony_http_kernel::event::ResponseEvent;
use symfony_http_kernel::exception::Throwable;
use symfony_http_kernel::http_kernel::KernelEvents;

const COMMENT: &[u8] = b"\n<!-- It works! -->\n";

/// Adds the listener.
pub fn register(dispatcher: &EventDispatcher, _services: &Arc<Services>) -> Outcome<()> {
    listen(dispatcher, KernelEvents::RESPONSE, 0, add_comment)
}

/// `handleEvent()`.
fn add_comment(event: &mut ResponseEvent) -> Result<(), Throwable> {
    if Zone::of_request(event.get_request()) != Zone::Frontend {
        return Ok(());
    }
    event.get_response().with_mut(|response| {
        let content = response.get_content();
        let content = content.map_or(&[][..], |content| content.as_bytes());
        let content = [content, COMMENT].concat();
        response
            .set_content(Some(content.into()))
            .map_err(|error| Arc::new(error) as Throwable)?;
        Ok(())
    })
}
