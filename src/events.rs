//! Listeners for the events of Symfony.

use std::sync::Arc;

use php2rs_compatibility_tools::value::Thrown;
use symfony_event_dispatcher::{
    EventDispatcher, EventDispatcherInterface, EventObject, EventSubscriber, Listener,
};
use symfony_http_kernel::exception::Throwable;

use crate::entity::Outcome;

/// Adds a function that is called for an event of the type `E`.
pub fn listen<E: EventObject>(
    dispatcher: &EventDispatcher,
    name: &str,
    priority: i64,
    function: impl Fn(&mut E) -> Result<(), Throwable> + Send + Sync + 'static,
) -> Outcome<()> {
    let listener = Listener::closure(move |event, _, _| match event.downcast_mut::<E>() {
        Some(event) => function(event).map_err(|error| Box::new(error) as _),
        None => Ok(()),
    });
    let added = dispatcher.add_listener(name, listener, priority);
    added.map_err(|error| refused(&error))
}

/// The error of a listener that cannot be added.
fn refused(error: &dyn std::error::Error) -> Thrown {
    Thrown::new("LogicException", error.to_string(), 0)
}

/// Adds the listeners of a subscriber.
pub fn subscribe(
    dispatcher: &EventDispatcher,
    subscriber: Arc<dyn EventSubscriber>,
) -> Outcome<()> {
    let added = dispatcher.add_subscriber(subscriber);
    added.map_err(|error| refused(&error))
}
