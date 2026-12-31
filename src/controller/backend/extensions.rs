//! Port of `src/Controller/Backend/ExtensionsController.php`: the list of the
//! extensions, and the page of one extension.

use php2rs_compatibility_tools::php_array;
use php2rs_compatibility_tools::value::{PhpArray, Thrown, Value};
use symfony_http_kernel::controller::Parameter;
use symfony_http_kernel::controller_resolver::Class;

use crate::controller::backend::{deny_access_unless_granted, page, services};
use crate::controller::{BACKEND_ZONE, Page, action, class as class_of, throwable};
use crate::extension::{self, Extension, Package};

pub(super) fn class() -> Class {
    let methods = vec![
        action("index", Vec::new(), |_| index()),
        action("viewExtension", vec![Parameter::new("name")], |arguments| {
            view(&arguments.text(1))
        }),
    ];
    let name = "Bolt\\Controller\\Backend\\ExtensionsController";
    class_of(name, Some(BACKEND_ZONE), methods)
}

/// `index()`.
fn index() -> Page {
    deny_access_unless_granted("extensions", &Value::Null)?;
    let services = services()?;
    let extensions = services.extensions().iter().map(Extension::value);
    page(
        "@bolt/pages/extensions.html.twig",
        php_array!["extensions" => PhpArray::list(extensions)],
    )
}

fn dependencies(package: &Package) -> PhpArray {
    let rows = package.dependencies.iter().map(|(name, version)| {
        php_array!["name" => name.as_str(), "version" => version.as_str()].into()
    });
    PhpArray::list(rows)
}

/// `viewExtension()`.
fn view(name: &str) -> Page {
    deny_access_unless_granted("extensions", &Value::Null)?;
    let services = services()?;
    let missing = |method: &str| {
        let message = format!("Call to a member function {method}() on null");
        throwable(Thrown::new("Error", message, 0))
    };
    let extension = extension::find(&services, &name.replace('/', "\\"))
        .ok_or_else(|| missing("getComposerPackage"))?;
    let package = extension.package.as_ref();
    let package = package.ok_or_else(|| missing("getName"))?;
    page(
        "@bolt/pages/extension_details.html.twig",
        php_array![
            "extension" => extension.value(),
            "dependencies" => dependencies(package),
        ],
    )
}
