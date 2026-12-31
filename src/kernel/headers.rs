//! The headers of `config/packages/nelmio_security.yaml`: what the listeners
//! of `NelmioSecurityBundle` do for these settings, written anew.

use symfony_http_foundation::exception::Error;
use symfony_http_foundation::response::Response;

/// The headers of each page.
const PAGE: [(&str, &str); 3] = [
    ("X-Content-Type-Options", "nosniff"),
    ("X-Frame-Options", "DENY"),
    ("X-XSS-Protection", "1; mode=block"),
];
/// The headers of each response, also of a redirect.
const ALL: [(&str, &str); 1] = [(
    "Referrer-Policy",
    "no-referrer, strict-origin-when-cross-origin",
)];

/// Adds the headers to the response of a main request.
pub(super) fn add(response: &mut Response) -> Result<(), Error> {
    let page: &[_] = if response.is_redirection() {
        &[]
    } else {
        &PAGE
    };
    for (name, value) in ALL.iter().chain(page) {
        // An answer of the API has its own header `X-Frame-Options`.
        if !response.headers().has(name) {
            response.headers_mut().set(name.as_bytes(), *value, true)?;
        }
    }
    Ok(())
}
