//! Port of `ApiPlatform\Metadata\Util\IriHelper`: the addresses of the pages
//! of a list, with the same parameters as the address of the request.

use php2rs_compatibility_tools::value::url::{
    QueryEncoding, bin2hex, hex2bin, http_build_query_with, urldecode,
};
use php2rs_compatibility_tools::value::vars::parse_str;
use php2rs_compatibility_tools::value::{PhpArray, PhpString};
use symfony_http_foundation::request::Request;
use symfony_http_foundation::request_stack::RequestHandle;

use crate::api::answer::lossy;
use crate::support::arr;

/// The name of the parameter with the number of the page.
const PAGE: &str = "page";

/// The address of a request, without the number of the page.
#[derive(Debug)]
pub(super) struct Address {
    path: String,
    parameters: PhpArray,
}

impl Address {
    pub(super) fn of_request(request: &RequestHandle) -> Self {
        // `getUri()` sorts the parameters.
        let address = lossy(request.with_mut(Request::get_uri));
        let address = address
            .split_once("://")
            .map_or(&*address, |(_, rest)| rest);
        let address = address.find('/').map_or("/", |start| &address[start..]);
        let (path, query) = address.split_once('?').unwrap_or((address, ""));
        let mut parameters = parameters(query);
        parameters.remove(&PAGE.into());
        Self {
            path: path.to_owned(),
            parameters,
        }
    }

    /// The path, without parameters.
    pub(super) fn path(&self) -> &str {
        &self.path
    }

    /// Whether the address has parameters that can make the list smaller.
    pub(super) fn has_filters(&self) -> bool {
        self.parameters
            .iter()
            .any(|(name, _)| arr::key_text(name) != "pagination")
    }

    /// `createIri()`.
    pub(super) fn page(&self, page: Option<i64>) -> String {
        let mut parameters = self.parameters.clone();
        if let Some(page) = page {
            parameters.insert(PAGE, page.into());
        }
        let query = http_build_query_with(&parameters, b"&", QueryEncoding::Rfc3986);
        let query = String::from_utf8(query.unwrap_or_default()).unwrap_or_default();
        if query.is_empty() {
            return self.path.clone();
        }
        let pairs: Vec<String> = query.split('&').map(without_index).collect();
        format!("{}?{}", self.path, pairs.join("&"))
    }
}

/// `RequestParser::parseRequestParams()`: as `parse_str()`, but a name can have
/// a space or a `.`.
fn parameters(query: &str) -> PhpArray {
    let query = query.replace("%5B", "[");
    let pairs: Vec<String> = query
        .split('&')
        .map(|pair| {
            let end = pair.find(['=', '[']).unwrap_or(pair.len());
            let name = bin2hex(&urldecode(&pair.as_bytes()[..end]));
            format!("{}{}", String::from_utf8_lossy(&name), &pair[end..])
        })
        .collect();
    let parameters = parse_str(pairs.join("&").as_bytes());
    let named = parameters.iter().map(|(name, value)| {
        let name = arr::key_text(name);
        let plain = hex2bin(name.as_bytes()).unwrap_or_else(|| name.into_bytes());
        (PhpString::from(plain), value.clone())
    });
    named.collect()
}

/// `id%5B0%5D=5` as `id%5B%5D=5`.
fn without_index(pair: &str) -> String {
    let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
    let is_index = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    let list = name
        .strip_suffix("%5D")
        .and_then(|name| name.rsplit_once("%5B"))
        .filter(|(_, index)| is_index(index));
    match list {
        Some((name, _)) => format!("{name}%5B%5D={value}"),
        None => format!("{name}={value}"),
    }
}

/// The addresses of the pages that a client can go to.
#[derive(Debug)]
pub(super) struct Pages {
    pub(super) current: i64,
    pub(super) last: i64,
}

impl Pages {
    pub(super) const fn is_paginated(&self) -> bool {
        self.last != 1
    }

    /// The number of this page, when there are more pages.
    pub(super) fn this(&self) -> Option<i64> {
        self.is_paginated().then_some(self.current)
    }

    pub(super) fn previous(&self) -> Option<i64> {
        (self.is_paginated() && self.current != 1).then(|| self.current - 1)
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::list("id%5B0%5D=5", "id%5B%5D=5")]
    #[case::inner("a%5B0%5D%5Bb%5D=5", "a%5B0%5D%5Bb%5D=5")]
    #[case::inner_list("a%5Bb%5D%5B12%5D=5", "a%5Bb%5D%5B%5D=5")]
    #[case::named("status%5Bx%5D=5", "status%5Bx%5D=5")]
    #[case::value("a=%5B0%5D", "a=%5B0%5D")]
    fn takes_the_index_away(#[case] pair: &str, #[case] expected: &str) {
        assert_eq!(without_index(pair), expected);
    }
}
