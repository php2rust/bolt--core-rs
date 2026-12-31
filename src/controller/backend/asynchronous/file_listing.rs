//! Port of `src/Controller/Backend/Async/FileListingController.php`: the
//! files that a user can choose for a field.

use php2rs_compatibility_tools::value::path::basename_str;
use php2rs_compatibility_tools::value::{PhpArray, Value};
use symfony_http_foundation::request::Request;
use symfony_http_foundation::request_stack::RequestHandle;
use symfony_http_kernel::controller_resolver::Class;
use symfony_http_kernel::exception::Throwable;

use crate::controller::backend::services;
use crate::controller::{ASYNC_ZONE, Page, action, class as class_of, foundation, json, throwable};
use crate::entity::Outcome;
use crate::files::index::Index;
use crate::files::{canonicalize, clean, relative};
use crate::services::Services;
use crate::site;

pub(super) fn class() -> Class {
    let index = action("index", Vec::new(), |arguments| {
        index(&arguments.request()?)
    });
    let name = "Bolt\\Controller\\Backend\\Async\\FileListingController";
    class_of(name, Some(ASYNC_ZONE), vec![index])
}

fn index(request: &RequestHandle) -> Page {
    let string = |name, default| {
        let text = request.with(|request| request.query().get_string(name, default));
        let text = text.map_err(foundation)?;
        Ok::<_, Throwable>(text.to_string_lossy().into_owned())
    };
    let location = string("location", "files")?;
    let cleaned = clean(&location).map_err(throwable)?;
    let top = cleaned.split('/').next().unwrap_or_default();
    let services = services()?;
    let permission = format!("list_files:{top}");
    let is_granted = services.is_granted(&permission, &Value::Null);
    if !is_granted.map_err(throwable)? {
        return json("permission denied", 401);
    }
    let address = request.with_mut(Request::get_path_info);
    let address = address.map_err(foundation)?.to_string_lossy().into_owned();
    let kind = string("type", "")?;
    let files = files(&services, &location, top, &kind, &address);
    json(files.map_err(throwable)?, 200)
}

fn files(
    services: &Services,
    location: &str,
    top: &str,
    kind: &str,
    address: &str,
) -> Outcome<PhpArray> {
    let site = site::current()?;
    let paths = site.config().paths();
    let public = services.public_folder().to_string_lossy();
    // A folder outside of the public files is an exception.
    let inside = |name: &str| -> Outcome<String> {
        canonicalize(&public, &relative(&paths.resolve_relative(name)?, &public)?)
    };
    let folder = inside(location)?;
    let top = inside(top)?;
    let index = Index {
        public: &public,
        path: &relative(&folder, &public)?,
        group: basename_str(&top),
        address,
    };
    index.get(site.config(), kind)
}
