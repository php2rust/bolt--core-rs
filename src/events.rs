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

use crate::entity::{Content, Outcome, User};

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

/// Port of `src/Event/ContentEvent.php`: something happens to a record.
#[derive(Clone, Debug)]
pub struct ContentEvent {
    content: Content,
}

impl ContentEvent {
    /// Before a record is stored.
    pub const PRE_SAVE: &str = "bolt.pre_save";
    /// After a record is stored.
    pub const POST_SAVE: &str = "bolt.post_save";
    /// Before the editor shows a record.
    pub const ON_EDIT: &str = "bolt.pre_edit";
    /// Before the preview of a record. It has the same name as [`ON_EDIT`].
    ///
    /// [`ON_EDIT`]: Self::ON_EDIT
    pub const ON_PREVIEW: &str = "bolt.pre_edit";
    /// Before the editor shows a copy of a record.
    pub const ON_DUPLICATE: &str = "bolt.on_duplicate";
    /// Before a new status is stored.
    pub const PRE_STATUS_CHANGE: &str = "bolt.pre_status_change";
    /// After a new status is stored.
    pub const POST_STATUS_CHANGE: &str = "bolt.post_status_change";
    /// Before a record is removed.
    pub const PRE_DELETE: &str = "bolt.pre_delete";
    /// After a record is removed.
    pub const POST_DELETE: &str = "bolt.post_delete";

    /// The event for a record.
    pub const fn new(content: Content) -> Self {
        Self { content }
    }

    /// `getContent()`.
    pub const fn content(&self) -> &Content {
        &self.content
    }
}

impl EventObject for ContentEvent {
    fn class(&self) -> &'static str {
        "Bolt\\Event\\ContentEvent"
    }
}

/// Port of `src/Event/UserEvent.php`: something happens to a user.
#[derive(Clone, Debug)]
pub struct UserEvent {
    user: User,
}

impl UserEvent {
    /// Before the form for a new user.
    pub const ON_ADD: &str = "bolt.users_pre_add";
    /// Before the form for a user.
    pub const ON_EDIT: &str = "bolt.users_pre_edit";
    /// Before a user is stored. It has the same name as [`ON_POST_SAVE`].
    ///
    /// [`ON_POST_SAVE`]: Self::ON_POST_SAVE
    pub const ON_PRE_SAVE: &str = "bolt.users_post_save";
    /// After a user is stored.
    pub const ON_POST_SAVE: &str = "bolt.users_post_save";

    /// The event for a user.
    pub const fn new(user: User) -> Self {
        Self { user }
    }

    /// `getUser()`.
    pub const fn user(&self) -> &User {
        &self.user
    }
}

impl EventObject for UserEvent {
    fn class(&self) -> &'static str {
        "Bolt\\Event\\UserEvent"
    }
}
