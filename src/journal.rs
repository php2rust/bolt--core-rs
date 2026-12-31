//! Port of `src/Log`: the log in the database, that the control panel shows.

use std::panic::Location;

use php2rs_compatibility_tools::php_array;
use php2rs_compatibility_tools::value::{PhpArray, PhpString, Value};
use php2rs_doctrine_orm::object::construct;
use php2rs_doctrine_orm::run_now::run_now;
use symfony_http_foundation::exception::Error;
use symfony_http_foundation::request::Request;

use crate::entity::{Entity, LOG, Log, Outcome, User};
use crate::services::Services;

/// `Monolog\Level`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    /// Details for a developer.
    Debug = 100,
    /// A normal event.
    Info = 200,
    /// A normal event of more importance.
    Notice = 250,
}

impl Level {
    const fn name(self) -> &'static str {
        match self {
            Self::Debug => "DEBUG",
            Self::Info => "INFO",
            Self::Notice => "NOTICE",
        }
    }
}

/// `RequestProcessor`: the request in which something happened.
fn request_data(request: &mut Request) -> Result<PhpArray, Error> {
    let text = |text: Option<PhpString>| text.map_or(Value::Null, Value::String);
    Ok(php_array![
        "client_ip" => text(request.get_client_ip()?),
        "client_port" => request.get_port()?,
        "uri" => Value::String(request.get_uri()?),
        "query_string" => text(request.get_query_string()?),
        "method" => Value::String(request.get_method()?),
    ])
}

fn user_data(user: &User) -> Outcome<PhpArray> {
    let roles = user.roles()?.into_iter().map(Value::from);
    Ok(php_array![
        "id" => user.read("id")?,
        "username" => user.identifier()?,
        "roles" => PhpArray::list(roles),
    ])
}

/// Adds an entry to the log. `source` is the PHP method that writes it, as
/// `Class::method`. The entry has the place in the Rust source, because there
/// is no PHP source.
#[track_caller]
pub fn write(
    services: &Services,
    level: Level,
    message: &str,
    context: PhpArray,
    source: (&str, &str),
) -> Outcome<()> {
    let place = Location::caller();
    let (class, function) = source;
    let location = php_array![
        "file" => format!("…/{}", place.file()),
        "line" => i64::from(place.line()),
        "class" => class,
        "type" => "->",
        "function" => function,
    ];
    let extra = services.request().with_mut(request_data);
    let extra = extra.map_err(|error| symfony_http_kernel::exception::to_thrown(&error))?;
    let user = services.user().map(|user| user_data(&user)).transpose()?;

    let entry = Log::from_object(construct(LOG, &[])?);
    entry.write("message", message)?;
    entry.write("level", level as i64)?;
    entry.write("levelName", level.name())?;
    entry.write("user", user.map_or(Value::Null, Value::Array))?;
    entry.write("location", location)?;
    entry.write("extra", extra)?;
    entry.write("context", context)?;
    let manager = services.manager();
    manager.persist(entry.object())?;
    run_now(manager.flush())
}
