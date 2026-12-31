//! Reads an address of another site for a widget.

use php2rs_compatibility_tools::value::{PhpArray, Value};
use symfony_http_client::{HttpClient, HttpClientInterface, Result};

use crate::configuration::Config;
use crate::support::arr;

/// For how many seconds a page waits for another site.
const TIMEOUT: i64 = 6;

/// The text at an address, with the setting `general/curl_options`.
pub(super) fn fetch(config: &Config, url: &str, query: Option<PhpArray>) -> Result<String> {
    let options = config.get("general/curl_options");
    let mut options = options.as_ref().map_or_default(arr::cast);
    options.insert("timeout", TIMEOUT.into());
    if let Some(query) = query {
        options.insert("query", Value::from(query));
    }
    let client = HttpClient::create(PhpArray::new(), 6, 50)?;
    let response = client.request("GET", url.as_bytes(), options)?;
    Ok(response.get_content(true)?.to_string_lossy().into_owned())
}
