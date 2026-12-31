//! Port of `src/Document.php`, `src/Detectors/Redirect.php` and the functions
//! for addresses in `src/functions.php` of `embed/embed`.

use std::fmt::Write as _;
use std::sync::LazyLock;

use encoding_rs::Encoding;
use php2rs_compatibility_tools::dom_html::{Document, NodeId, load_html};
use php2rs_compatibility_tools::value::Thrown;
use php2rs_compatibility_tools::value::html::html_entity_decode;
use psr_http_message::Uri;
use regex::Regex;

use crate::embed::{Answer, uri};
use crate::entity::Outcome;

/// The name of an encoding in a header or in a page.
static CHARSET: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r#"(?i)charset=["']?([^\s;"'>]+)"#).ok());

/// A page of another site.
pub struct Page {
    /// The address in the request.
    pub requested: Uri,
    /// The address of the page.
    pub address: Uri,
    document: Option<Document>,
}

impl Page {
    pub(super) fn new(requested: Uri, answer: Answer) -> Self {
        let text = decoded(&answer.content_type, &answer.body);
        Self {
            address: answer.location.unwrap_or_else(|| requested.clone()),
            requested,
            document: load_html(text.as_bytes()).ok(),
        }
    }

    /// The first element with this name and these attributes, and the value of
    /// another attribute of it.
    fn find(&self, name: &str, attributes: &[(&str, &str)], wanted: &str) -> Option<Vec<u8>> {
        let document = self.document.as_ref()?;
        let is_match = |node: &NodeId| {
            document.name(*node) == Some(name)
                && attributes.iter().all(|(name, value)| {
                    let found = document.attribute(*node, name);
                    found.is_some_and(|found| found.value().eq_ignore_ascii_case(value.as_bytes()))
                })
        };
        let mut open = vec![0];
        while let Some(node) = open.pop() {
            if is_match(&node) {
                let value = document.attribute(node, wanted)?.value().to_vec();
                return Some(value);
            }
            open.extend(document.children(node).iter().rev());
        }
        None
    }

    /// `Document::link('alternate', …)`: the address in a `<link>`.
    pub(super) fn alternate(&self, kind: &str) -> Option<Uri> {
        let address = self.find("link", &[("rel", "alternate"), ("type", kind)], "href")?;
        if address.is_empty() {
            return None;
        }
        self.resolve(&address).ok()
    }

    /// `Redirect::detect()`: the address in `<meta http-equiv="refresh">`.
    pub(super) fn refresh(&self) -> Outcome<Option<Uri>> {
        let value = self.find("meta", &[("http-equiv", "refresh")], "content");
        let value = html_entity_decode(&value.unwrap_or_default());
        let value = String::from_utf8_lossy(&value);
        let value = value.split_whitespace().collect::<Vec<_>>().join(" ");
        let start = value.to_ascii_lowercase().find("url=");
        let address = start.and_then(|start| value.get(start + "url=".len()..));
        address
            .filter(|address| !address.is_empty())
            .map(|address| self.resolve(address.trim_matches(['\'', '"']).as_bytes()))
            .transpose()
    }

    /// `Extractor::resolveUri()`: an address in this page.
    fn resolve(&self, address: &[u8]) -> Outcome<Uri> {
        let is_word = |byte: &u8| byte.is_ascii_alphanumeric() || *byte == b'_';
        let scheme = address.iter().position(|byte| !is_word(byte));
        let scheme = scheme.filter(|end| *end > 0 && address.get(*end) == Some(&b':'));
        let scheme = scheme.and_then(|end| address.get(..end));
        let is_web = |scheme: &[u8]| {
            scheme.eq_ignore_ascii_case(b"http") || scheme.eq_ignore_ascii_case(b"https")
        };
        if !scheme.is_none_or(is_web) {
            let address = String::from_utf8_lossy(address);
            let message = format!("Uri string must use http or https scheme ({address})");
            return Err(Thrown::new("InvalidArgumentException", message, 0));
        }
        resolved(&self.address, uri(address)?)
    }
}

/// The text of a page without other characters than those of ASCII, so that
/// the parser does not look for the encoding.
fn decoded(content_type: &str, body: &[u8]) -> String {
    let start = String::from_utf8_lossy(body);
    let encoding = [content_type, &start].into_iter().find_map(|text| {
        let found = CHARSET.as_ref()?.captures(text)?;
        Encoding::for_label(found.get(1)?.as_str().trim_matches(',').as_bytes())
    });
    let (text, _) = encoding
        .unwrap_or(encoding_rs::UTF_8)
        .decode_without_bom_handling(body);
    let mut plain = String::with_capacity(text.len());
    for character in text.chars() {
        if character.is_ascii() {
            plain.push(character);
        } else {
            // A `String` takes each text.
            let _ = write!(plain, "&#{};", u32::from(character));
        }
    }
    plain
}

/// `resolveUri()`: an address in a page with another address.
fn resolved(base: &Uri, mut address: Uri) -> Outcome<Uri> {
    let has_host = !address.get_host().is_empty();
    let has_scheme = !address.get_scheme().is_empty();
    if address.get_path().is_empty() && !has_host && !has_scheme {
        let query = address.get_query();
        let query = if query.is_empty() {
            base.get_query()
        } else {
            query
        };
        address = address
            .with_path(base.get_path().as_bytes())?
            .with_query(query.as_bytes())?;
    } else {
        let path = resolved_path(
            &base.get_path().to_string_lossy(),
            &address.get_path().to_string_lossy(),
        );
        address = address.with_path(path.as_bytes())?;
    }
    if !has_host {
        address = address
            .with_host(base.get_host().as_bytes())?
            .with_port(base.get_port())?;
    }
    if !has_scheme {
        address = address.with_scheme(base.get_scheme().as_bytes())?;
    }
    let path = clean_path(&address.get_path().to_string_lossy());
    Ok(address.with_path(path.as_bytes())?.with_fragment(b""))
}

/// `resolvePath()`.
fn resolved_path(base: &str, path: &str) -> String {
    if path.is_empty() || path.starts_with('/') {
        return path.to_owned();
    }
    let folder = base.rsplit_once('/').map_or("", |(folder, _)| folder);
    let path = format!("{folder}/{path}");
    let mut parts = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            part => parts.push(part),
        }
    }
    let last = path.rsplit('/').next().unwrap_or_default();
    let is_folder = !parts.is_empty() && matches!(last, "" | "." | "..");
    let end = if is_folder { "/" } else { "" };
    format!("/{}{end}", parts.join("/"))
}

/// `cleanPath()`: the path without empty parts and without the key of a
/// session.
fn clean_path(path: &str) -> String {
    let mut clean = String::with_capacity(path.len());
    for character in path.chars() {
        if character != '/' || !clean.ends_with('/') {
            clean.push(character);
        }
    }
    if let Some(end) = clean.rfind(";jsessionid=") {
        clean.truncate(end);
    }
    if path.is_empty() {
        clean.push('/');
    }
    clean
}
