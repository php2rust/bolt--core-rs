//! Port of `src/Controller/Backend/Async/SelectOptionsController.php`: the
//! records that a field of the type `select` offers.

use php2rs_compatibility_tools::value::{PhpArray, Value, ops, php_array};
use symfony_http_foundation::request_stack::RequestHandle;
use symfony_http_kernel::controller_resolver::Class;

use crate::controller::backend::deny_access_unless_granted;
use crate::controller::{ASYNC_ZONE, Page, action, class as class_of, json, parameter, throwable};
use crate::entity::Field;
use crate::support::arr;
use crate::twig::choice::{MOST_CHOICES, most_records, options_of_type};

pub(super) fn class() -> Class {
    let options = action("handleSelectOptions", Vec::new(), |arguments| {
        options(&arguments.request()?)
    });
    let name = "Bolt\\Controller\\Backend\\Async\\SelectOptionsController";
    class_of(name, Some(ASYNC_ZONE), vec![options])
}

fn options(request: &RequestHandle) -> Page {
    deny_access_unless_granted("upload", &Value::Null)?;
    let value = |name| parameter(request, name).unwrap_or_default();
    let values = arr::text(&value("values"));
    let mut parts = values.split('/');
    let content_type = parts.next().unwrap_or_default();
    let format = parts.next().unwrap_or_default();
    let limit = value("limit");
    let limit = if limit.is_truthy() {
        ops::to_int(&limit)
    } else {
        most_records(MOST_CHOICES).map_err(throwable)?
    };
    let parameters = php_array!["limit" => limit, "order" => value("order")];
    let definition: PhpArray = php_array!["type" => "generic"];
    let field = Field::from_definition(&definition, &arr::text(&value("name")), "");
    let options =
        field.and_then(|field| options_of_type(content_type, &parameters, &field, format));
    json(options.map_err(throwable)?, 200)
}
