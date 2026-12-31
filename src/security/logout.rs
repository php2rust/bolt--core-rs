//! The addresses of `logout_path()` and `logout_url()`: the part of
//! `Symfony\Bundle\SecurityBundle\EventListener\FirewallListener` that tells
//! them the firewall of the request.

use std::sync::Arc;

use symfony_http_foundation::request_stack::{RequestHandle, RequestStack};
use symfony_http_kernel::event::RequestEvent;
use symfony_http_kernel::exception::Throwable;
use symfony_security_core::authentication::token::storage::token_storage::TokenStorageInterface;
use symfony_security_http::firewall::FirewallListenerInterface;
use symfony_security_http::logout::LogoutUrlGenerator;

use super::http::Generator;
use crate::routing::Urls;

/// The route that ends a session.
pub(super) const ROUTE: &str = "bolt_logout";

/// `security.logout_url_generator`.
pub fn generator(
    requests: RequestStack,
    urls: Urls,
    tokens: Arc<dyn TokenStorageInterface>,
) -> LogoutUrlGenerator {
    let router = Arc::new(Generator(urls));
    let generator = LogoutUrlGenerator::new(Some(requests), Some(router), Some(tokens));
    generator.register_listener("main", ROUTE, None, None, None, None);
    generator
}

/// The first listener of a firewall.
pub(super) struct CurrentFirewall {
    pub(super) name: &'static str,
    pub(super) generator: Arc<LogoutUrlGenerator>,
}

impl FirewallListenerInterface for CurrentFirewall {
    fn class(&self) -> &'static str {
        "Symfony\\Bundle\\SecurityBundle\\EventListener\\FirewallListener"
    }

    fn supports(&self, _: &RequestHandle) -> Result<Option<bool>, Throwable> {
        Ok(Some(true))
    }

    fn authenticate(&self, _: &mut RequestEvent) -> Result<(), Throwable> {
        self.generator.set_current_firewall(Some(self.name), None);
        Ok(())
    }
}
