//! The formats of the API, and which one a client asks for: the trait
//! `ContentNegotiationTrait` of API Platform with the parts of
//! `Negotiation\Negotiator` that it needs.

use php2rs_compatibility_tools::value::Value;
use symfony_http_foundation::request_stack::RequestHandle;
use symfony_http_kernel::exception::{HttpArgs, HttpException, Throwable};

use crate::support::arr;

/// A form of an answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Format {
    /// The name, also the end of an address such as `/api/contents.jsonld`.
    pub name: &'static str,
    /// The media types that a client can ask for. The first one is that of the
    /// answer.
    pub types: &'static [&'static str],
}

/// JSON.
pub const JSON: Format = Format {
    name: "json",
    types: &["application/json"],
};
/// JSON-LD with the words of Hydra.
pub const JSON_LD: Format = Format {
    name: "jsonld",
    types: &["application/ld+json"],
};
/// JSON:API.
pub const JSON_API: Format = Format {
    name: "jsonapi",
    types: &["application/vnd.api+json"],
};
/// The formats of the resources: `api_platform.formats`.
pub const RESOURCES: &[Format] = &[JSON, JSON_LD, JSON_API];
/// The description of the API for `OpenAPI`.
pub const OPEN_API: Format = Format {
    name: "jsonopenapi",
    types: &["application/vnd.openapi+json"],
};
/// The same in YAML.
pub const OPEN_API_YAML: Format = Format {
    name: "yamlopenapi",
    types: &["application/vnd.openapi+yaml"],
};
/// A page of the site.
pub const HTML: Format = Format {
    name: "html",
    types: &["text/html"],
};
/// The formats of the documentation: `api_platform.docs_formats`.
pub const DOCUMENTATION: &[Format] = &[JSON_LD, OPEN_API, HTML, OPEN_API_YAML];
/// The formats of errors: `api_platform.error_formats`.
const ERRORS: &[Format] = &[
    JSON_LD,
    Format {
        name: "jsonproblem",
        types: &["application/problem+json"],
    },
    Format {
        name: "json",
        types: &["application/problem+json", "application/json"],
    },
];

/// One of the entries of an `Accept` header.
struct Accepted {
    main: String,
    sub: String,
    parameters: usize,
    quality: f64,
}

impl Accepted {
    /// `new Accept($accept)`, `None` when the entry is not a media type.
    fn new(entry: &str) -> Option<Self> {
        let mut parts = entry.split(';');
        let name = parts.next()?.trim().to_ascii_lowercase();
        let name = if name == "*" { "*/*" } else { &name };
        let (main, sub) = name.split_once('/')?;
        if main.is_empty() || sub.is_empty() || sub.contains('/') {
            return None;
        }
        let mut accepted = Self {
            main: main.to_owned(),
            sub: sub.to_owned(),
            parameters: 0,
            quality: 1.0,
        };
        for (name, value) in parts.filter_map(|part| part.split_once('=')) {
            if name.trim().eq_ignore_ascii_case("q") {
                let value = value.trim_matches([' ', '"']);
                accepted.quality = value.parse().unwrap_or_default();
            } else {
                accepted.parameters += 1;
            }
        }
        Some(accepted)
    }

    /// How well a media type fits, `None` when it does not. The types of the
    /// API have no parameters, so an entry with parameters never fits.
    fn score(&self, media_type: &str) -> Option<u8> {
        let (main, sub) = media_type.split_once('/')?;
        let is_main = self.main == main;
        if self.parameters > 0 || !(is_main || self.main == "*") {
            return None;
        }
        let main_score = if is_main { 100 } else { 0 };
        if self.sub == "*" || self.sub == sub {
            return Some(main_score + if self.sub == sub { 10 } else { 0 });
        }
        // The two parts of a type such as `ld+json` can be a `*` too.
        let (start, end) = self.sub.split_once('+')?;
        let (type_start, type_end) = sub.split_once('+')?;
        let fits = |wanted: &str, held: &str| wanted == "*" || wanted == held;
        if !(start == "*" || end == "*") || !fits(start, type_start) || !fits(end, type_end) {
            return None;
        }
        Some(main_score + if start == type_start { 10 } else { 0 } + u8::from(end == type_end))
    }
}

/// The entries of a header. A `,` in quotes does not end an entry.
fn entries(header: &str) -> Vec<Accepted> {
    let mut is_quoted = false;
    header
        .split(|c| {
            is_quoted ^= c == '"';
            c == ',' && !is_quoted
        })
        .filter_map(Accepted::new)
        .collect()
}

/// `Negotiator::getBest()`: the media type that a client likes most.
fn best<'a>(header: &str, types: &[&'a str]) -> Option<&'a str> {
    let accepted = entries(header);
    let mut best: Option<(&str, f64)> = None;
    for media_type in types {
        let mut found: Option<(u8, f64)> = None;
        for entry in &accepted {
            if let Some(score) = entry.score(media_type)
                && found.is_none_or(|(held, _)| held < score)
            {
                found = Some((score, entry.quality));
            }
        }
        if let Some((_, quality)) = found
            && best.is_none_or(|(_, held)| held < quality)
        {
            best = Some((media_type, quality));
        }
    }
    best.map(|(media_type, _)| media_type)
}

/// Why a client gets none of the formats.
enum Refusal {
    /// The end of the address names another format.
    Unknown(String),
    /// The header `Accept` has only other formats.
    NotAcceptable(String),
}

fn header(request: &RequestHandle) -> Option<String> {
    request.with(|request| {
        let header = request.headers().get("Accept", None);
        header.map(|header| header.to_string_lossy().into_owned())
    })
}

/// The format at the end of the address.
fn of_address(request: &RequestHandle) -> Option<String> {
    let format = request.with(|request| request.attributes().get("_format", Value::Null));
    Some(arr::text(&format)).filter(|format| !matches!(format.as_str(), "" | "0"))
}

/// `getRequestFormat()`.
fn negotiate(
    accept: Option<&str>,
    address: Option<&str>,
    formats: &'static [Format],
) -> Result<Format, Refusal> {
    let named = address.map(|name| formats.iter().find(|format| format.name == name));
    let named = match named {
        Some(None) => return Err(Refusal::Unknown(address.unwrap_or_default().to_owned())),
        Some(found) => found,
        None => None,
    };
    let Some(accept) = accept else {
        return Ok(*named.unwrap_or(&formats[0]));
    };
    let types: Vec<&str> = match named {
        Some(format) => format.types.to_vec(),
        None => formats
            .iter()
            .flat_map(|format| format.types)
            .copied()
            .collect(),
    };
    let media_type = best(accept, &types).or_else(|| {
        accept
            .contains("*/*")
            .then(|| types.first().copied())
            .flatten()
    });
    media_type
        .and_then(|found| formats.iter().find(|format| format.types.contains(&found)))
        .copied()
        .ok_or_else(|| {
            Refusal::NotAcceptable(format!(
                "Requested format \"{accept}\" is not supported. Supported MIME types are \"{}\".",
                types.join("\", \"")
            ))
        })
}

/// The format for a request, one of `formats`.
pub fn of_request(
    request: &RequestHandle,
    formats: &'static [Format],
) -> Result<Format, Throwable> {
    let refused = |refusal| match refusal {
        Refusal::Unknown(name) => {
            let message = format!("Format \"{name}\" is not supported");
            HttpException::not_found(HttpArgs::message(message))
        }
        Refusal::NotAcceptable(message) => {
            HttpException::not_acceptable(HttpArgs::message(message))
        }
    };
    let address = of_address(request);
    let format = negotiate(header(request).as_deref(), address.as_deref(), formats)
        .map_err(|refusal| refused(refusal).throwable())?;
    // An answer without a type, such as that of the firewall, gets this one.
    request.with_mut(|request| {
        request.set_format(format.name, format.types.iter().copied());
        request.set_request_format(Some(format.name.into()));
    });
    Ok(format)
}

/// Whether an error has the words of Hydra, for a request that another format
/// than JSON is right for.
pub fn is_error_in_hydra(request: &RequestHandle) -> bool {
    let address = of_address(request);
    let address = address.as_deref();
    let address = address.filter(|name| ERRORS.iter().any(|format| format.name == *name));
    let accept = header(request);
    let format = negotiate(accept.as_deref(), address, ERRORS);
    let format = format.or_else(|_| negotiate(None, address, ERRORS));
    format.is_ok_and(|format| format == JSON_LD)
}

/// `getInputFormat()`: the format of the document in a request, `None` when the
/// request does not say it.
pub fn of_content(
    request: &RequestHandle,
    formats: &[Format],
) -> Result<Option<Format>, Throwable> {
    let stated = request.with(|request| request.headers().get("Content-Type", None));
    let stated = stated.map_or_default(|stated| stated.to_string_lossy().into_owned());
    if stated.is_empty() {
        return Ok(None);
    }
    let media_type = stated.split(';').next().unwrap_or_default().trim();
    let found = formats
        .iter()
        .find(|format| format.types.contains(&media_type));
    found.copied().map(Some).ok_or_else(|| {
        let types: Vec<&str> = formats
            .iter()
            .flat_map(|format| format.types)
            .copied()
            .collect();
        let message = format!(
            "The content-type \"{stated}\" is not supported. Supported MIME types are \"{}\".",
            types.join("\", \"")
        );
        HttpException::unsupported_media_type(HttpArgs::message(message)).throwable()
    })
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    fn name(accept: Option<&str>, address: Option<&str>) -> Option<&'static str> {
        let format = negotiate(accept, address, RESOURCES);
        format.ok().map(|format| format.name)
    }

    #[rstest]
    #[case::none(None, Some("json"))]
    #[case::all("*/*", Some("json"))]
    #[case::one_star("*", Some("json"))]
    #[case::application("application/*", Some("json"))]
    #[case::linked("application/ld+json", Some("jsonld"))]
    #[case::upper_case("Application/LD+JSON", Some("jsonld"))]
    #[case::quality("application/json;q=0.1, application/ld+json", Some("jsonld"))]
    #[case::browser("text/html,application/xml;q=0.9,*/*;q=0.8", Some("json"))]
    #[case::plus("application/*+json", Some("jsonld"))]
    #[case::parameter("application/json; version=1", None)]
    #[case::all_with_parameter("*/*; charset=utf-8", Some("json"))]
    #[case::image("image/png", None)]
    #[case::no_type("garbage", None)]
    fn chooses_a_format(
        #[case] accept: impl Into<Option<&'static str>>,
        #[case] expected: Option<&str>,
    ) {
        assert_eq!(name(accept.into(), None), expected);
    }

    #[rstest]
    #[case::same("*/*", "jsonapi", Some("jsonapi"))]
    #[case::other_type("application/json", "jsonapi", None)]
    #[case::unknown("*/*", "xml", None)]
    fn the_address_has_a_format(
        #[case] accept: &str,
        #[case] address: &str,
        #[case] expected: Option<&str>,
    ) {
        assert_eq!(name(Some(accept), Some(address)), expected);
    }
}
