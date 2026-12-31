//! Port of `src/Twig/TextExtension.php` and `JsonExtension.php`, and of the
//! texts of `HtmlExtension.php`.

use php2rs_compatibility_tools::date::DateTimeImmutable;
use php2rs_compatibility_tools::regex::Pcre;
use php2rs_compatibility_tools::value::json::{decode_assoc, decode_object};
use php2rs_compatibility_tools::value::random::random_bytes;
use php2rs_compatibility_tools::value::url::urldecode;
use php2rs_compatibility_tools::value::{Key, PhpArray, PhpString, Thrown, Value, numeric};
use twig::runtime::{Call, R};

use crate::entity::Outcome;
use crate::excerpt::without_tags;
use crate::support::{arr, json, str};
use crate::twig::Arguments;
use crate::{markdown as markup, site};

mod title_case;

/// `JSON_BIGINT_AS_STRING`.
const BIGINT_AS_STRING: i64 = 2;
/// `JSON_OBJECT_AS_ARRAY`.
const OBJECT_AS_ARRAY: i64 = 1;

/// `testJson()`.
#[expect(
    clippy::unnecessary_wraps,
    reason = "compiled templates call all functions in one way"
)]
pub fn is_json(_: &Call<'_>, arguments: Vec<Value>) -> R {
    Ok(Value::Bool(json::is_json(Arguments(arguments).value(0))))
}

/// `jsonDecode()`.
pub fn json_decode(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let arguments = Arguments(arguments);
    let text = arguments.text(0)?;
    let depth = usize::try_from(arguments.int(2)).unwrap_or(0);
    let options = arguments.int(3);
    let bigint_as_string = options & BIGINT_AS_STRING != 0;
    let as_array =
        arguments.is_on(1) || (arguments.value(1).is_null() && options & OBJECT_AS_ARRAY != 0);
    let decode = if as_array {
        decode_assoc
    } else {
        decode_object
    };
    let decoded = decode(text.as_bytes(), depth, bigint_as_string);
    Ok(decoded.map_err(|error| {
        let message = format!("json_decode error: {}", error.message());
        Thrown::new("InvalidArgumentException", message, 0)
    })?)
}

/// `markdown()`.
pub fn markdown(_: &Call<'_>, arguments: Vec<Value>) -> R {
    Ok(markup::parse(&Arguments(arguments).text(0)?).into())
}

/// `sanitise()`.
pub fn sanitise(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let html = Arguments(arguments).text(0)?;
    Ok(site::current()?.sanitise(&html).into())
}

/// `Str::shyphenate()`: soft hyphens in the words with 19 letters or more.
pub fn shy(_: &Call<'_>, arguments: Vec<Value>) -> R {
    const LONGEST: usize = 18;
    const PART: usize = 10;
    let text = Arguments(arguments).text(0)?;
    let mut result = String::with_capacity(text.len());
    let mut rest = text.as_str();
    while !rest.is_empty() {
        let end = rest
            .find(|c: char| !c.is_ascii_alphanumeric())
            .unwrap_or(rest.len());
        let (word, after) = rest.split_at(end);
        for (index, letter) in word.chars().enumerate() {
            if word.len() > LONGEST && index > 0 && index % PART == 0 {
                result.push_str("&shy;");
            }
            result.push(letter);
        }
        let gap = after.chars().next().map_or(0, char::len_utf8);
        result.push_str(&after[..gap]);
        rest = &after[gap..];
    }
    Ok(result.into())
}

/// `placeholders()`: `{year}`, `{random}` and those that the template gives.
pub fn placeholders(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let arguments = Arguments(arguments);
    let now = DateTimeImmutable::now();
    let mut replacements = PhpArray::new();
    for (name, format) in [
        ("year", "Y"),
        ("month", "m"),
        ("day", "d"),
        ("date", "Y-m-d"),
    ] {
        replacements.insert(name, now.format(format).into());
    }
    let random = random_bytes(4)?;
    let random = random.iter().map(|byte| format!("{byte:02x}"));
    replacements.insert("random", random.collect::<String>().into());
    let replacements = PhpArray::merge(&[&replacements, &arguments.array(1)]);
    let text = replace(&arguments.text(0)?, r"/\{([A-Z0-9_]+)\}/i", |groups| {
        let name = groups[1].to_lowercase();
        match replacements.get_bytes(name.as_bytes()) {
            Some(value) => arr::text(value),
            None => groups[0].to_owned(),
        }
    })?;
    Ok(text.into())
}

/// `preg_replace_callback()` for texts.
fn replace(
    text: &str,
    pattern: &str,
    mut callback: impl FnMut(&[&str]) -> String,
) -> Outcome<String> {
    let pattern = compiled(pattern)?;
    let replaced = pattern.replace_callback(text.as_bytes(), |groups| {
        let groups: Vec<&str> = groups
            .iter()
            .map(|group| std::str::from_utf8(group.unwrap_or_default()).unwrap_or_default())
            .collect();
        callback(&groups).into_bytes()
    });
    let replaced =
        replaced.map_err(|error| Thrown::new("RuntimeException", error.to_string(), 0))?;
    Ok(String::from_utf8_lossy(&replaced).into_owned())
}

fn compiled(pattern: &str) -> Outcome<Pcre> {
    Pcre::new(pattern.as_bytes())
        .map_err(|error| Thrown::new("RuntimeException", error.to_string(), 0))
}

/// `safeString()`.
pub fn safe_string(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let arguments = Arguments(arguments);
    let (text, more) = (arguments.text(0)?, arguments.text(2)?);
    Ok(if arguments.is_on(1) {
        str::make_safe_strict(&text, &more).into()
    } else {
        str::make_safe(&text, &more).into()
    })
}

/// `plainText()`.
pub fn plain_text(_: &Call<'_>, arguments: Vec<Value>) -> R {
    Ok(without_tags(&Arguments(arguments).text(0)?).into())
}

/// `titleCase()`.
pub fn title_case(_: &Call<'_>, arguments: Vec<Value>) -> R {
    Ok(title_case::title_case(&Arguments(arguments).text(0)?)?.into())
}

/// `slug()`.
pub fn slug(_: &Call<'_>, arguments: Vec<Value>) -> R {
    Ok(str::slug(&Arguments(arguments).text(0)?).into())
}

/// `ucwords()`: a word starts after one of the delimiters. Without them only
/// the first letter of the text changes.
pub fn ucwords(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let arguments = Arguments(arguments);
    let delimiters = arguments.text(1)?;
    let mut is_start = true;
    let words: String = arguments
        .text(0)?
        .chars()
        .map(|c| {
            let result = if is_start { c.to_ascii_uppercase() } else { c };
            is_start = delimiters.contains(c);
            result
        })
        .collect();
    Ok(words.into())
}

/// `pregReplace()`.
pub fn preg_replace(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let arguments = Arguments(arguments);
    let text = arguments.text(0)?;
    let pattern = compiled(&arguments.text(1)?)?;
    let failed = |error: php2rs_compatibility_tools::regex::MatchError| {
        Thrown::new("RuntimeException", error.to_string(), 0)
    };
    // The part of the text that is after the last allowed replacement.
    let mut end = text.len();
    if let Ok(limit) = usize::try_from(arguments.int(3)) {
        let found = pattern.captures_all(text.as_bytes()).map_err(failed)?;
        if let Some(Some((start, _))) = found.get(limit).and_then(|groups| groups.first()) {
            end = *start;
        }
    }
    let replacement = arguments.text(2)?;
    let mut replaced = pattern
        .replace(&text.as_bytes()[..end], replacement.as_bytes())
        .map_err(failed)?;
    replaced.extend_from_slice(&text.as_bytes()[end..]);
    Ok(Value::String(PhpString::from(replaced)))
}

/// `formatBytes()`: `1536` is `1.5 KB`.
#[expect(
    clippy::unnecessary_wraps,
    reason = "compiled templates call all functions in one way"
)]
pub fn format_bytes(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let arguments = Arguments(arguments);
    Ok(bytes(arguments.int(0), arguments.int(1)).into())
}

/// A number of bytes as a text for people.
pub fn bytes(size: i64, precision: i64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    #[expect(clippy::cast_precision_loss, reason = "PHP divides as floats too")]
    let mut size = size.max(0) as f64;
    let mut unit = 0;
    while size >= 1024.0 && unit + 1 < UNITS.len() {
        size /= 1024.0;
        unit += 1;
    }
    let size = numeric::float_to_string(numeric::round(size, precision));
    format!("{size} {}", UNITS[unit])
}

/// `urlDecode()`: a text, or an array for the query of an address.
pub fn url_decode(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let text = Arguments(arguments).text(0)?;
    let decoded = |text: &str| Value::String(PhpString::from(urldecode(text.as_bytes())));
    if text.find('=').unwrap_or(0) == 0 {
        return Ok(decoded(&text));
    }
    let mut parameters = PhpArray::new();
    for part in text.split('&') {
        let mut part = part.split('=');
        let name = decoded(part.next().unwrap_or_default());
        let value = decoded(part.next().unwrap_or_default());
        parameters.insert(Key::from_value(&name).unwrap_or(Key::Int(0)), value);
    }
    Ok(parameters.into())
}
