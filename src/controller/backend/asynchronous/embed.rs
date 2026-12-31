//! Port of `src/Controller/Backend/Async/EmbedController.php`: the data for an
//! embed of a page of another site.

use php2rs_compatibility_tools::value::Value;
use symfony_http_foundation::request_stack::RequestHandle;
use symfony_http_kernel::controller_resolver::Class;

use crate::controller::backend::deny_access_unless_granted;
use crate::controller::{
    ASYNC_ZONE, Page, action, class as class_of, json, json_error, parameter, refused_token,
    validate_csrf,
};
use crate::support::arr;
use crate::{address, embed};

pub(super) fn class() -> Class {
    let fetch = action("fetchEmbed", Vec::new(), |arguments| {
        fetch(&arguments.request()?)
    });
    let name = "Bolt\\Controller\\Backend\\Async\\EmbedController";
    class_of(name, Some(ASYNC_ZONE), vec![fetch])
}

fn fetch(request: &RequestHandle) -> Page {
    deny_access_unless_granted("fetch_embed_data", &Value::Null)?;
    if validate_csrf(request, "editrecord").is_err() {
        return refused_token();
    }
    let url = parameter(request, "url").map_or_else(String::new, |url| arr::text(&url));
    let read = || {
        address::assert_safe(&url)?;
        embed::about(&embed::Crawler::new()?, &url)
    };
    match read() {
        Ok(data) => json(Value::Array(data), 200),
        Err(error) => json_error(&error.message.to_string_lossy(), 400),
    }
}
