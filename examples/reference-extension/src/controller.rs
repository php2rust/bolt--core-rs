//! Port of `src/Controller/Controller.php`. Its route is in
//! `config/routes.yaml`.

use bolt::controller::{Arguments, Page, action, class, render_only};
use php2rs_compatibility_tools::value::php_array;
use symfony_http_kernel::controller::Parameter;
use symfony_http_kernel::controller_resolver::{ClassRegistry, DeclarationError};

const CLASS: &str = "AcmeCorp\\ReferenceExtension\\Controller\\Controller";

/// Declares the controller.
pub fn declare(classes: &mut ClassRegistry) -> Result<(), DeclarationError> {
    let name = Parameter::new("name").with_default("foo".into());
    classes.declare_class(class(CLASS, None, vec![action("index", vec![name], index)]))
}

/// `index()`.
fn index(arguments: &Arguments<'_>) -> Page {
    let context = php_array![
        "title" => "AcmeCorp Reference Extension",
        // The first argument is the request.
        "name" => arguments.text(1),
    ];
    render_only("@reference-extension/page.html.twig", context)
}
