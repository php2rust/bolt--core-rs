//! The addresses of the site for the parts of the Security component that
//! redirect a visitor, or that compare the path of a request with a route.

use std::sync::Arc;

use php2rs_compatibility_tools::value::{PhpArray, PhpString};
use symfony_http_foundation::request::Request;
use symfony_http_kernel::exception::Throwable;
use symfony_routing::exception::Error;
use symfony_routing::url_generator::ReferenceType;
use symfony_security_http::http_utils::{HttpUtils, UrlGenerator, UrlMatcher};

use crate::routing::{RouteMatcher, Urls};

/// Only an address of the site itself is a target of a redirect. The cookie of
/// the session is only sent with HTTPS, so the address must have it too.
const OWN_ADDRESS: &str = "{^https://%s$}i";

pub(super) struct Generator(pub(super) Urls);

impl UrlGenerator for Generator {
    fn generate(
        &self,
        name: &[u8],
        parameters: PhpArray,
        reference_type: ReferenceType,
    ) -> Result<PhpString, Error> {
        self.0.address(name, parameters, reference_type)
    }

    fn context_base_url(&self) -> PhpString {
        self.0.base_url()
    }

    fn set_context_base_url(&self, base_url: &[u8]) {
        self.0.set_base_url(base_url);
    }
}

struct Matcher(RouteMatcher);

impl UrlMatcher for Matcher {
    fn context_scheme(&self) -> PhpString {
        self.0.scheme()
    }

    fn match_request(&self, request: &mut Request) -> Option<Result<PhpArray, Throwable>> {
        Some(self.0.find(request))
    }

    fn match_path(&self, pathinfo: &[u8]) -> Result<PhpArray, Throwable> {
        self.0.find_path(pathinfo)
    }
}

/// `security.http_utils`.
pub(super) fn utils(urls: &Urls, matcher: &RouteMatcher) -> Arc<HttpUtils> {
    Arc::new(HttpUtils::new(
        Some(Arc::new(Generator(urls.clone()))),
        Some(Arc::new(Matcher(matcher.clone()))),
        Some(OWN_ADDRESS),
        None,
    ))
}
