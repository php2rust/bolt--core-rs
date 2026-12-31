//! Port of `src/Event/Subscriber/ContentSaveSubscriber.php`: writes in the
//! log what happens to the records. There is no cache to clear, because the
//! menus and the lists are not cached.

use std::sync::Arc;

use symfony_event_dispatcher::EventDispatcher;

use crate::controller::throwable;
use crate::editing::log_context;
use crate::entity::Outcome;
use crate::events::{ContentEvent, listen};
use crate::journal::{self, Level};
use crate::services::Services;

const PRIORITY: i64 = 100;

/// Registers the subscriber.
pub fn register(dispatcher: &EventDispatcher, services: &Arc<Services>) -> Outcome<()> {
    let log = [
        (
            ContentEvent::POST_SAVE,
            "Saved content \"{title}\" ({content_type} № {content_id})",
            "postSave",
        ),
        // The record is gone after it is removed.
        (
            ContentEvent::PRE_DELETE,
            "Deleted content \"{title}\" ({content_type} № {content_id})",
            "preDelete",
        ),
    ];
    for (event, message, function) in log {
        let own = Arc::clone(services);
        listen(
            dispatcher,
            event,
            PRIORITY,
            move |event: &mut ContentEvent| {
                let context = log_context(event.content()).map_err(throwable)?;
                let class = "Bolt\\Event\\Subscriber\\ContentSaveSubscriber";
                journal::write(&own, Level::Info, message, context, (class, function))
                    .map_err(throwable)
            },
        )?;
    }
    Ok(())
}
