//! Port of `src/TextExtension.php`.

use php2rs_compatibility_tools::regex::{Pcre, preg_quote};
use php2rs_compatibility_tools::value::html::{Quotes, htmlentities_once};
use php2rs_compatibility_tools::value::{PhpArray, Thrown, Value, ops, string};
use twig::runtime::{Call, R};

use crate::arguments::{Arguments, cast, text as text_value};

/// The groups of a match.
type Groups<'a> = [Option<&'a [u8]>];

/// `preg_replace_callback()`.
fn replace(
    pattern: &[u8],
    text: &[u8],
    callback: impl FnMut(&Groups<'_>) -> Vec<u8>,
) -> Result<Vec<u8>, Thrown> {
    let failed = |message: String| Thrown::new("RuntimeException", message, 0);
    Pcre::new(pattern)
        .map_err(|error| failed(error.to_string()))?
        .replace_callback(text, callback)
        .map_err(|error| failed(error.to_string()))
}

/// The text of a group, empty when it took no part in the match.
fn group<'a>(groups: &Groups<'a>, number: usize) -> &'a [u8] {
    groups.get(number).copied().flatten().unwrap_or_default()
}

/// `|paragraph`.
pub fn paragraph(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let arguments = Arguments::new("TextExtension::paragraph", arguments);
    let Some(value) = arguments.optional_text(0, "value")? else {
        return Ok(Value::Null);
    };
    let text = string::trim(value.as_bytes());
    let text = replace(br"~\n(\s*)\n\s*~", text, |groups| {
        [b"</p>\n", group(groups, 1), b"<p>"].concat()
    })?;
    let text = replace(br"~(?<!</p>)\n\s*~", &text, |_| b"<br>\n".to_vec())?;
    Ok(text_value([b"<p>", &*text, b"</p>"].concat()))
}

/// `|line`.
pub fn line(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let arguments = Arguments::new("TextExtension::line", arguments);
    let Some(value) = arguments.optional_text(0, "value")? else {
        return Ok(Value::Null);
    };
    let index = arguments.int(1).checked_sub(1);
    let index = index.and_then(|index| usize::try_from(index).ok());
    let line = index.and_then(|index| value.as_bytes().split(|byte| *byte == b'\n').nth(index));
    Ok(line.map_or(Value::Null, text_value))
}

/// `|less`.
pub fn less(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let arguments = Arguments::new("TextExtension::less", arguments);
    let Some(value) = arguments.optional_text(0, "value")? else {
        return Ok(Value::Null);
    };
    let replacement = arguments.text(1, "replace")?;
    let mark = arguments.text(2, "break")?.as_bytes().to_ascii_lowercase();
    let text = value.as_bytes().to_ascii_lowercase();
    let position = (0..=text.len()).find(|start| text[*start..].starts_with(&mark));
    Ok(match position {
        Some(position) => {
            text_value([&value.as_bytes()[..position], replacement.as_bytes()].concat())
        }
        None => value.into(),
    })
}

/// `|truncate`: the length is in bytes, as in PHP.
pub fn truncate(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let arguments = Arguments::new("TextExtension::truncate", arguments);
    let Some(value) = arguments.optional_text(0, "value")? else {
        return Ok(Value::Null);
    };
    let length = arguments.int(1);
    let replacement = arguments.text(2, "replace")?;
    let (text, replacement) = (value.as_bytes(), replacement.as_bytes());
    if i64::try_from(text.len()).is_ok_and(|bytes| bytes <= length) {
        return Ok(value.into());
    }
    // `substr()` counts a length below zero from the end.
    let kept = length.saturating_sub_unsigned(replacement.len() as u64);
    let kept = usize::try_from(kept).unwrap_or_else(|_| {
        let left_out = usize::try_from(kept.unsigned_abs()).unwrap_or(usize::MAX);
        text.len().saturating_sub(left_out)
    });
    let kept = &text[..kept.min(text.len())];
    Ok(text_value([kept, replacement].concat()))
}

/// The links of a text. While the text changes, `<1>` is the first one.
#[derive(Default)]
struct Links {
    html: Vec<Vec<u8>>,
    /// The attributes of new links.
    attributes: Vec<u8>,
    /// The mode `all`: also addresses without a protocol.
    is_all: bool,
}

impl Links {
    /// Keeps a piece of HTML and gives its place holder.
    fn push(&mut self, html: Vec<u8>) -> Vec<u8> {
        self.html.push(html);
        format!("<{}>", self.html.len()).into_bytes()
    }

    fn link(&mut self, address: &[&[u8]], text: &[u8]) -> Vec<u8> {
        let start = [b"<a", &*self.attributes, b" href=\""].concat();
        self.push([&*start, &address.concat(), b"\">", text, b"</a>"].concat())
    }

    /// `linkifyHttp()`.
    fn http(&mut self, protocol: &[u8], text: &[u8]) -> Result<Vec<u8>, Thrown> {
        let pattern: &[u8] = if self.is_all {
            br"~(?:(https?)://([^\s<>]+)|(?<!\w@)\b([^\s<>@]+?\.[^\s<>]+)(?<![\.,:]))~i"
        } else {
            br#"~(?:(https?)://([^\s<>]+)|(?<!\w@)\b(www\.[^\s<>]+?\.[^\s<>]+))(?<![\.,:;\?!\'"\|])~i"#
        };
        replace(pattern, text, |groups| {
            let own = match group(groups, 1) {
                b"" => protocol,
                own => own,
            };
            let address = [group(groups, 2), group(groups, 3)].concat();
            let end = address.iter().rposition(|byte| *byte != b'/');
            let text = &address[..end.map_or(0, |end| end + 1)];
            self.link(&[own, b"://", &address], text)
        })
    }

    /// `linkifyMail()`.
    fn mail(&mut self, text: &[u8]) -> Result<Vec<u8>, Thrown> {
        let pattern = br#"~([^\s<>]+?@[^\s<>]+?\.[^\s<>]+)(?<![.,:;?!\'"|])~"#;
        replace(pattern, text, |groups| {
            self.link(&[b"mailto:", group(groups, 1)], group(groups, 1))
        })
    }

    /// `linkifyOther()`.
    fn other(&mut self, protocol: &[u8], text: &[u8]) -> Result<Vec<u8>, Thrown> {
        let mut protocol = protocol.to_vec();
        if !protocol.contains(&b':') {
            let has_host = matches!(&*protocol, b"ftp" | b"tftp" | b"ssh" | b"scp");
            protocol.extend_from_slice(if has_host { b"://" } else { b":" });
        }
        let pattern = if self.is_all {
            br"~([^\s<>]+)(?<![\.,:])~i".to_vec()
        } else {
            let end = br#"([^\s<>]+)(?<![\.,:;\?!\'"\|])~i"#;
            [b"~", &*preg_quote(&protocol, Some(b'~')), end].concat()
        };
        replace(&pattern, text, |groups| {
            self.link(&[&protocol, group(groups, 1)], group(groups, 1))
        })
    }
}

/// ` name="value"` for each attribute.
fn attributes(values: &PhpArray) -> Result<Vec<u8>, Thrown> {
    let mut html = Vec::new();
    for (name, value) in values.iter() {
        let value = ops::to_string(value)?;
        // The other entities would stay without this.
        let value = string::str_replace(b"&", b"&amp;", value.as_bytes()).0;
        let value = htmlentities_once(&value, Quotes::Both);
        html.extend([b" ", &*name.bytes(), b"=\"", &value, b"\""].concat());
    }
    Ok(html)
}

/// `|linkify`.
pub fn linkify(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let arguments = Arguments::new("TextExtension::linkify", arguments);
    let Some(value) = arguments.optional_text(0, "value")? else {
        return Ok(Value::Null);
    };
    let protocols = match arguments.value(1) {
        Value::Null => PhpArray::list(["http", "mail"].map(Value::from)),
        protocols => cast(protocols),
    };
    let mut links = Links {
        html: Vec::new(),
        attributes: attributes(&cast(arguments.value(2)))?,
        is_all: arguments.text(3, "mode")?.as_bytes() == b"all",
    };
    let mut text = replace(br"~(<a .*?>.*?</a>|<.*?>)~i", value.as_bytes(), |groups| {
        links.push(group(groups, 1).to_vec())
    })?;
    for protocol in protocols.values() {
        let protocol = ops::to_string(protocol)?;
        text = match protocol.as_bytes() {
            b"http" | b"https" => links.http(protocol.as_bytes(), &text)?,
            b"mail" => links.mail(&text)?,
            protocol => links.other(protocol, &text)?,
        };
    }
    let text = replace(br"/<(\d+)>/", &text, |groups| {
        let number = str::from_utf8(group(groups, 1)).ok();
        let number = number.and_then(|number| number.parse::<usize>().ok());
        let index = number.and_then(|number| number.checked_sub(1));
        let html = index.and_then(|index| links.html.get(index));
        html.cloned().unwrap_or_default()
    })?;
    Ok(text_value(text))
}
