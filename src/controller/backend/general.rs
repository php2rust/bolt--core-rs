//! Port of `GeneralController.php`, `LogViewerController.php` and
//! `ClearCacheController.php` in `src/Controller/Backend`: the pages about the
//! program, the log and the cache.

use std::env::consts::OS;
use std::fs;
use std::path::Path;

use php2rs_compatibility_tools::php_array;
use php2rs_compatibility_tools::value::{PhpArray, Thrown, Value, ops};
use php2rs_doctrine_orm::exception::from_dbal;
use php2rs_doctrine_orm::run_now::run_now;
use symfony_console::exception::ConsoleError;
use symfony_console::input::input::Input;
use symfony_console::output::output::BufferedOutput;
use symfony_console::style::symfony_style::SymfonyStyle;
use symfony_filesystem::{Error as FileError, Filesystem};
use symfony_http_foundation::request_stack::RequestHandle;
use symfony_http_kernel::controller_resolver::Class;
use symfony_http_kernel::kernel::VERSION as SYMFONY;

use crate::controller::backend::{deny_access_unless_granted, page, services};
use crate::controller::{
    BACKEND_ZONE, Page, action, add_flash, class as class_of, page_number, throwable,
};
use crate::doctrine::Manager;
use crate::doctrine::dialect::Dialect;
use crate::entity::Outcome;
use crate::files::failed;
use crate::repository::{content, log};
use crate::site;
use crate::support::arr;
use crate::support::str::ucfirst;

/// The messages on the page with examples.
const EXAMPLES: [(&str, &str); 4] = [
    (
        "success",
        "<strong>Well done!</strong> You successfully read this important alert message.",
    ),
    (
        "info",
        "<strong>Heads up!</strong> This alert needs your attention, but it's not super important.",
    ),
    (
        "warning",
        "<strong>Warning!</strong> Better check yourself, you're not looking too good.",
    ),
    (
        "danger",
        "<strong>Oh snap!</strong> Change a few things up and try submitting again.",
    ),
];

pub(super) fn classes() -> [Class; 3] {
    let class = |name: &str, methods| {
        let name = format!("Bolt\\Controller\\Backend\\{name}Controller");
        class_of(&name, Some(BACKEND_ZONE), methods)
    };
    let general = vec![
        action("about", Vec::new(), |_| about()),
        action("kitchensink", Vec::new(), |arguments| {
            kitchensink(&arguments.request()?)
        }),
    ];
    let log_viewer = action("index", Vec::new(), |arguments| {
        log_viewer(&arguments.request()?)
    });
    let clear_cache = action("index", Vec::new(), |arguments| {
        clear_cache(&arguments.request()?)
    });
    [
        class("General", general),
        class("LogViewer", vec![log_viewer]),
        class("ClearCache", vec![clear_cache]),
    ]
}

/// `Doctrine\Version::getPlatform()`.
fn platform(manager: &Manager) -> Outcome<PhpArray> {
    let connection = manager.get_connection();
    let version = run_now(async {
        connection
            .get_server_version()
            .await
            .map_err(|e| from_dbal(&e))
    })?;
    let driver = match Dialect::of(&**manager) {
        Dialect::Sqlite => "sqlite",
        Dialect::MySql => "mysql",
        Dialect::PostgreSql => "pgsql",
    };
    Ok(php_array![
        "driver_name" => driver,
        "server_version" => version,
        "connection_status" => "",
    ])
}

/// `about()`. It does not have the settings of PHP.
fn about() -> Page {
    deny_access_unless_granted("about", &Value::Null)?;
    let release = fs::read_to_string("/proc/sys/kernel/osrelease").unwrap_or_default();
    let platform = platform(services()?.manager()).map_err(throwable)?;
    let parameters = php_array![
        "installType" => "Rust program",
        "platform" => platform,
        "symfony" => format!("v{SYMFONY}"),
        "os_name" => ucfirst(OS),
        "os_version" => release.trim(),
    ];
    page("@bolt/pages/about.html.twig", parameters)
}

/// `kitchensink()`: examples of what a page can have.
fn kitchensink(request: &RequestHandle) -> Page {
    deny_access_unless_granted("kitchensink", &Value::Null)?;
    let site = site::current().map_err(throwable)?;
    let types = site.section("contenttypes");
    let types: Vec<String> = types
        .values()
        .map(|definition| arr::text_of(&arr::cast(definition), "slug"))
        .collect();
    let first = content::Page { number: 1, size: 4 };
    let records = content::latest(services()?.manager(), &types, first).map_err(throwable)?;
    for (kind, message) in EXAMPLES {
        add_flash(request, kind, message)?;
    }
    let parameters = php_array![
        "title" => "Kitchensink",
        "subtitle" => "To show a number of different things, on one page",
        "records" => Value::new_object(records),
    ];
    page("@bolt/pages/kitchensink.html.twig", parameters)
}

/// `LogViewerController::index()`.
fn log_viewer(request: &RequestHandle) -> Page {
    deny_access_unless_granted("systemlog", &Value::Null)?;
    let site = site::current().map_err(throwable)?;
    let amount = site.config().get("general/log/amount");
    let amount = amount.map_or(10, |amount| ops::to_int(&amount));
    let number = page_number(request).map_err(throwable)?;
    let items = log::latest(services()?.manager(), number, amount).map_err(throwable)?;
    page(
        "@bolt/pages/logviewer.html.twig",
        php_array!["items" => Value::new_object(items)],
    )
}

/// Removes the caches as `cache:clear` does: under another name first, so that
/// another request never sees a half of them.
fn remove_caches(folder: &Path) -> Result<(), FileError> {
    let old = folder.with_extension("old");
    let (folder, old) = (folder.to_string_lossy(), old.to_string_lossy());
    let (folder, old) = (folder.as_bytes(), old.as_bytes());
    Filesystem.remove(&[old])?;
    if Filesystem.exists(&[folder])? {
        Filesystem.rename(folder, old, false)?;
    }
    Filesystem.mkdir(folder, 0o777)?;
    Filesystem.remove(&[old])
}

/// The output of the command `cache:clear --no-warmup`.
fn report() -> Result<String, ConsoleError> {
    let input = Input::array(PhpArray::new(), None)?;
    let mut output = BufferedOutput::new(None, false, None);
    let mut style = SymfonyStyle::new(&input, &mut output)?;
    style.comment(&[
        "Clearing the cache for the <info>prod</info> environment with debug <info>false</info>",
    ])?;
    style
        .success(&["Cache for the \"prod\" environment (debug=false) was successfully cleared."])?;
    Ok(output.fetch())
}

/// `ClearCacheController::index()`.
fn clear_cache(request: &RequestHandle) -> Page {
    deny_access_unless_granted("clearcache", &Value::Null)?;
    remove_caches(services()?.cache_folder()).map_err(|error| throwable(failed(&error)))?;
    let output = report()
        .map_err(|error| throwable(Thrown::new("RuntimeException", error.to_string(), 0)))?;
    add_flash(request, "success", "label.cache_cleared")?;
    page(
        "@bolt/pages/clearcache.html.twig",
        php_array!["output" => output],
    )
}
