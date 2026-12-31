//! Port of the part of `src/OEmbed.php` of `embed/embed` that finds the source
//! of the data, with the classes `OEmbed` of the sites in `src/Adapters`.

use std::sync::LazyLock;

use php2rs_compatibility_tools::value::url::http_build_query;
use php2rs_compatibility_tools::value::vars::parse_str;
use php2rs_compatibility_tools::value::{PhpArray, php_array};
use psr_http_message::Uri;
use regex::{Regex, RegexSet, RegexSetBuilder};

use crate::embed::page::Page;
use crate::embed::uri;
use crate::entity::Outcome;
use crate::support::arr;

/// The types of a `<link>` to the data of a page.
const TYPES: [&str; 4] = [
    "application/json+oembed",
    "text/json+oembed",
    "application/xml+oembed",
    "text/xml+oembed",
];

const TWITTER: &str = "https://publish.twitter.com/oembed";
const INSTAGRAM: &str = "https://graph.facebook.com/v25.0/instagram_oembed";
const FACEBOOK: &str = "https://graph.facebook.com/v25.0/oembed_";

/// A message on Twitter.
static MESSAGE: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^/([^/]+)/status(?:es)?/([0-9]+)").ok());

/// A song or a list of `music.163.com`.
static SONG: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^/(?:m/)?(song|album|playlist|mv)\?(.*)$").ok());

/// The sites that give data without a `<link>` in their pages.
static PROVIDERS: LazyLock<Providers> = LazyLock::new(Providers::read);

struct Providers {
    patterns: RegexSet,
    /// The source of the data for each pattern.
    sources: Vec<String>,
}

impl Providers {
    fn read() -> Self {
        let text = include_str!("../../data/embeds/providers.json");
        let providers: serde_json::Map<String, serde_json::Value> =
            serde_json::from_str(text).unwrap_or_default();
        let known = providers.iter().flat_map(|(source, patterns)| {
            let patterns = patterns.as_array().into_iter().flatten();
            patterns.filter_map(move |pattern| Some((source.clone(), pattern.as_str()?)))
        });
        let (sources, patterns): (Vec<_>, Vec<_>) = known.unzip();
        let patterns = RegexSetBuilder::new(patterns)
            .case_insensitive(true)
            .unicode(true)
            .size_limit(usize::MAX)
            .build();
        Self {
            patterns: patterns.unwrap_or_default(),
            sources,
        }
    }

    /// `searchEndpoint()`.
    fn source(&self, address: &str) -> Option<&str> {
        let first = self.patterns.matches(address).into_iter().next()?;
        self.sources.get(first).map(String::as_str)
    }
}

/// Where the data of a page is.
pub struct Source {
    pub address: Uri,
    /// The value of `url` when the data has none.
    pub page: Option<String>,
}

fn text(address: &Uri) -> String {
    address.to_php_string().to_string_lossy().into_owned()
}

fn is_of(address: &Uri, site: &str) -> bool {
    let host = address.get_host().to_string_lossy().into_owned();
    let rest = host.strip_suffix(site);
    rest.is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
}

/// The address of the data for a page.
fn question(source: &str, page: &str) -> Outcome<Uri> {
    let query: PhpArray = php_array!["url" => page, "format" => "json"];
    let query = http_build_query(&query, b"&").unwrap_or_default();
    uri(source.as_bytes())?.with_query(&query)
}

/// `ExtractorFactory::normalizeUri()`: the page for an address of which the
/// part after `#` names the page.
pub fn normalized(address: &Uri) -> Outcome<Uri> {
    let fragment = address.get_fragment().to_string_lossy().into_owned();
    let song = SONG.as_ref().and_then(|song| song.captures(&fragment));
    match song {
        Some(song) if is_of(address, "music.163.com") => {
            let path = format!("/{}", &song[1]);
            let page = address.with_path(path.as_bytes())?;
            Ok(page.with_query(song[2].as_bytes())?.with_fragment(b""))
        }
        _ => Ok(address.clone()),
    }
}

/// `detectEndpoint()`.
pub fn source(page: &Page) -> Outcome<Option<Source>> {
    let address = &page.address;
    if is_of(address, "facebook.com") {
        let address = facebook(address)?;
        return Ok(Some(Source {
            address,
            page: None,
        }));
    }
    if is_of(address, "instagram.com") {
        let is_sign_in = address.get_path().to_string_lossy().contains("login");
        let address = if is_sign_in { &page.requested } else { address };
        let address = question(INSTAGRAM, &text(address))?;
        return Ok(Some(Source {
            address,
            page: None,
        }));
    }
    let is_twitter = is_of(address, "twitter.com") || is_of(address, "x.com");
    if is_twitter && let Some(message) = message(&page.requested).or_else(|| message(address)) {
        return Ok(Some(Source {
            address: question(TWITTER, &message)?,
            page: Some(message),
        }));
    }
    if let Some(address) = TYPES.iter().find_map(|kind| page.alternate(kind)) {
        let query = parse_str(address.get_query().as_bytes());
        let query = http_build_query(&query, b"&").unwrap_or_default();
        return Ok(Some(Source {
            address: address.with_query(&query)?,
            page: None,
        }));
    }
    known(page)
}

/// `detectEndpointFromProviders()`.
fn known(page: &Page) -> Outcome<Option<Source>> {
    let address = text(&page.address);
    let requested = text(&page.requested);
    if let Some(source) = PROVIDERS.source(&address) {
        return Ok(Some(Source {
            address: question(source, &address)?,
            page: None,
        }));
    }
    let Some(source) = PROVIDERS.source(&requested) else {
        return Ok(None);
    };
    Ok(Some(Source {
        address: question(source, &requested)?,
        page: Some(requested),
    }))
}

/// `getStatusUri()` of Twitter: the address of a message.
fn message(address: &Uri) -> Option<String> {
    let host = address.get_host().to_string_lossy().to_lowercase();
    let host = ["www.", "mobile."]
        .iter()
        .find_map(|start| host.strip_prefix(start))
        .unwrap_or(&host);
    if !matches!(host, "twitter.com" | "x.com") {
        return None;
    }
    let path = address.get_path().to_string_lossy().into_owned();
    let found = MESSAGE.as_ref()?.captures(&path)?;
    Some(format!("https://{host}/{}/status/{}", &found[1], &found[2]))
}

/// `detectEndpoint()` of Facebook.
fn facebook(address: &Uri) -> Outcome<Uri> {
    let mut address = address.clone();
    if address.get_path().to_string_lossy().contains("login") {
        let query = parse_str(address.get_query().as_bytes());
        let next = query.get(&"next".into()).map(arr::text);
        if let Some(next) = next.filter(|next| !matches!(next.as_str(), "" | "0")) {
            address = uri(next.as_bytes())?;
        }
    }
    let path = address.get_path().to_string_lossy().into_owned();
    let has = |starts: &[&str], parts: &[&str]| {
        starts.iter().any(|start| path.starts_with(start))
            || parts.iter().any(|part| path.contains(part))
    };
    let posts = [
        "/photo.php",
        "/permalink.php",
        "/media/",
        "/questions/",
        "/notes/",
    ];
    let kind = if has(&["/video.php"], &["/videos/", "/reel/"]) {
        "video"
    } else if has(&posts, &["/photos/", "/posts/", "/activity/"]) {
        "post"
    } else {
        "page"
    };
    question(&format!("{FACEBOOK}{kind}"), &text(&address))
}
