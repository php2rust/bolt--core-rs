//! Listeners for the events of Symfony.

use std::collections::HashMap;
use std::sync::Arc;

use php2rs_compatibility_tools::value::Thrown;
use symfony_event_dispatcher::{
    Callable, EventDispatcher, EventDispatcherInterface, EventObject, EventSubscriber, Listener,
    Subscription,
};
use symfony_http_kernel::exception::Throwable;
use symfony_security_core::authentication_events;
use symfony_security_http::security_events;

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

/// A subscriber that names some of its events by their classes.
///
/// The Security component sends these events under another name, and a
/// listener of the class would never be called. In PHP the container
/// translates them (`event_dispatcher.event_aliases`).
struct Named(Arc<dyn EventSubscriber>);

impl Callable for Named {
    fn class(&self) -> &'static str {
        self.0.class()
    }

    fn call(
        &self,
        method: &str,
        event: &mut dyn EventObject,
        name: &str,
        dispatcher: &dyn EventDispatcherInterface,
    ) -> Result<(), symfony_event_dispatcher::Throwable> {
        self.0.call(method, event, name, dispatcher)
    }
}

impl EventSubscriber for Named {
    fn subscribed_events(&self) -> Vec<(&'static str, Subscription)> {
        let aliases = authentication_events::ALIASES
            .into_iter()
            .chain(security_events::ALIASES);
        let aliases: HashMap<_, _> = aliases.collect();
        let events = self.0.subscribed_events().into_iter();
        events
            .map(|(event, methods)| (*aliases.get(event).unwrap_or(&event), methods))
            .collect()
    }
}

/// Adds the listeners of a subscriber.
pub fn subscribe(
    dispatcher: &EventDispatcher,
    subscriber: Arc<dyn EventSubscriber>,
) -> Outcome<()> {
    let added = dispatcher.add_subscriber(Arc::new(Named(subscriber)));
    added.map_err(|error| refused(&error))
}
