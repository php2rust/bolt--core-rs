//! Port of `src/Utils/UrlSafetyChecker.php`: whether the site may read an
//! address that a user gives. It must not be an address in its own network.

use std::net::ToSocketAddrs;

use php2rs_compatibility_tools::value::Thrown;
use php2rs_compatibility_tools::value::random::random_bytes;
use php2rs_compatibility_tools::value::url::{bin2hex, parse_url};
use symfony_http_foundation::ip_utils::is_private_ip;

use crate::entity::Outcome;

/// The bytes in the name of a temporary file.
const NAME_BYTES: i64 = 6;

/// `assertSafe()`.
pub fn assert_safe(url: &str) -> Outcome<()> {
    let refused = |message: &str| Err(Thrown::new("RuntimeException", message, 0));
    let text = |part: Option<Vec<u8>>| {
        let part = part.filter(|part| !matches!(part.as_slice(), b"" | b"0"))?;
        Some(String::from_utf8_lossy(&part).into_owned())
    };
    let parts = parse_url(url.as_bytes());
    let parts = parts.and_then(|parts| Some((text(parts.scheme)?, text(parts.host)?)));
    let Some((scheme, host)) = parts else {
        return refused("The provided URL is not valid.");
    };
    let scheme = scheme.to_lowercase();
    if !matches!(scheme.as_str(), "http" | "https") {
        return refused(&format!("The URL scheme \"{scheme}\" is not allowed."));
    }
    match look_up(&host) {
        Host::Public => Ok(()),
        Host::Private => {
            refused("The provided URL resolves to a non-public IP address and is not allowed.")
        }
        Host::Unknown => refused("The host of the provided URL could not be resolved."),
    }
}

/// Where a host is.
pub enum Host {
    Public,
    /// At least one of its addresses is in the network of the site.
    Private,
    /// It has no address.
    Unknown,
}

pub fn look_up(host: &str) -> Host {
    let host = host.trim_matches(['[', ']']);
    let Ok(addresses) = (host, 0).to_socket_addrs() else {
        return Host::Unknown;
    };
    for address in addresses {
        let ip = address.ip().to_canonical();
        let is_public = !ip.is_unspecified()
            && !ip.is_multicast()
            && is_private_ip(&ip.to_string()).is_ok_and(|is_private| !is_private);
        if !is_public {
            return Host::Private;
        }
    }
    Host::Public
}

/// `bin2hex(random_bytes(6))`: the name of a temporary file.
pub fn random_name() -> Outcome<String> {
    let bytes = random_bytes(NAME_BYTES)?;
    Ok(String::from_utf8_lossy(&bin2hex(&bytes)).into_owned())
}
