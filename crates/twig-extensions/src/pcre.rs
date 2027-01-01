//! Port of `src/PcreExtension.php`.

use std::fmt;

use php2rs_compatibility_tools::regex::{Pcre, preg_quote};
use php2rs_compatibility_tools::value::{PhpArray, PhpString, Thrown, Value, ops};
use twig::Error;
use twig::runtime::{Call, R};

use crate::arguments::{Arguments, text};

/// The error of a filter for a pattern that is wrong, or that takes too long.
fn wrong(pattern: &str) -> Error {
    let message = format!("Error in regular expression: {pattern}");
    Error::runtime(message, -1, None)
}

/// Compiles a pattern.
fn compile(pattern: &PhpString) -> R<Pcre> {
    Pcre::new(pattern.as_bytes()).map_err(|_| wrong(&pattern.to_string_lossy()))
}

/// The result of a search, with the error of the filter for a failure.
fn searched<T>(result: Result<T, impl fmt::Display>, pattern: &PhpString) -> R<T> {
    result.map_err(|_| wrong(&pattern.to_string_lossy()))
}

/// `|preg_quote`.
pub fn quote(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let arguments = Arguments::new("PcreExtension::quote", arguments);
    let Some(value) = arguments.optional_text(0, "value")? else {
        return Ok(Value::Null);
    };
    let delimiter = arguments.text(1, "delimiter")?;
    let delimiter = delimiter.as_bytes().first().copied();
    Ok(text(preg_quote(value.as_bytes(), delimiter)))
}

/// `|preg_match`.
pub fn matches(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let arguments = Arguments::new("PcreExtension::match", arguments);
    let Some(value) = arguments.optional_text(0, "value")? else {
        return Ok(false.into());
    };
    let pattern = arguments.text(1, "pattern")?;
    let found = compile(&pattern)?.is_match(value.as_bytes());
    Ok(searched(found, &pattern)?.into())
}

/// `|preg_get`: a group at the end that took no part in the match is not
/// there; one before the last is an empty text.
pub fn get(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let arguments = Arguments::new("PcreExtension::get", arguments);
    let Some(value) = arguments.optional_text(0, "value")? else {
        return Ok(Value::Null);
    };
    let pattern = arguments.text(1, "pattern")?;
    let found = compile(&pattern)?.captures_from(value.as_bytes(), 0);
    let groups = searched(found, &pattern)?.unwrap_or_default();
    let last = groups.iter().rposition(Option::is_some);
    let number = usize::try_from(arguments.int(2)).ok();
    let Some(number) = number.filter(|number| last.is_some_and(|last| *number <= last)) else {
        return Ok(Value::Null);
    };
    let (start, end) = groups[number].unwrap_or_default();
    Ok(text(&value.as_bytes()[start..end]))
}

/// `|preg_get_all`.
pub fn get_all(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let arguments = Arguments::new("PcreExtension::getAll", arguments);
    let Some(value) = arguments.optional_text(0, "value")? else {
        return Ok(Value::Null);
    };
    let pattern = arguments.text(1, "pattern")?;
    let compiled = compile(&pattern)?;
    let all = searched(compiled.captures_all(value.as_bytes()), &pattern)?;
    let number = usize::try_from(arguments.int(2)).ok();
    let Some(number) = number.filter(|number| *number <= compiled.group_count()) else {
        return Ok(PhpArray::new().into());
    };
    let texts = all.iter().map(|groups| {
        let (start, end) = groups.get(number).copied().flatten().unwrap_or_default();
        text(&value.as_bytes()[start..end])
    });
    Ok(PhpArray::list(texts).into())
}

/// `|preg_grep`.
pub fn grep(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let arguments = Arguments::new("PcreExtension::grep", arguments);
    let Some(values) = arguments.optional_array(0, "values")? else {
        return Ok(Value::Null);
    };
    let pattern = arguments.text(1, "pattern")?;
    let is_inverted = arguments.text(2, "flags")?.as_bytes() == b"invert";
    let compiled = compile(&pattern)?;
    let mut kept = PhpArray::new();
    for (key, value) in values.iter() {
        let found = compiled.is_match(ops::to_string(value)?.as_bytes());
        if searched(found, &pattern)? != is_inverted {
            kept.insert(key.clone(), value.clone());
        }
    }
    Ok(kept.into())
}

/// Refuses the old modifier `e`, which ran the replacement as PHP code.
fn assert_no_eval(patterns: &[PhpString]) -> R<()> {
    let has_eval = patterns.iter().any(|pattern| {
        let pattern = pattern.as_bytes();
        let last = pattern
            .iter()
            .rposition(|byte| Some(byte) == pattern.first());
        last.is_some_and(|last| pattern[last..].contains(&b'e'))
    });
    if has_eval {
        let message = "Using the eval modifier for regular expressions is not allowed";
        return Err(Error::runtime(message, -1, None));
    }
    Ok(())
}

/// The members of a list, or one value, as texts.
fn texts(value: &Value) -> Result<Vec<PhpString>, Thrown> {
    match value {
        Value::Array(members) => members.values().map(ops::to_string).collect(),
        value => Ok(vec![ops::to_string(value)?]),
    }
}

/// The patterns with their replacements, and the limit.
struct Replacements {
    steps: Vec<(Pcre, PhpString, PhpString)>,
    limit: Option<usize>,
}

impl Replacements {
    /// The arguments of `|preg_replace` and `|preg_filter`.
    fn new(arguments: &Arguments, function: &str) -> R<Self> {
        let patterns = texts(arguments.value(1))?;
        assert_no_eval(&patterns)?;
        let replacement = arguments.value(2);
        let is_list = matches!(replacement, Value::Array(_));
        if is_list && !matches!(arguments.value(1), Value::Array(_)) {
            let message = format!(
                "{function}(): Argument #1 ($pattern) must be of type array when argument #2 \
                 ($replacement) is an array, string given"
            );
            return Err(Thrown::new("TypeError", message, 0).into());
        }
        let replacements = texts(replacement)?;
        let steps = patterns.into_iter().enumerate().map(|(index, pattern)| {
            let index = if is_list { index } else { 0 };
            let replacement = replacements.get(index).cloned();
            let replacement = replacement.unwrap_or_else(|| PhpString::from(""));
            Ok((compile(&pattern)?, pattern, replacement))
        });
        Ok(Self {
            steps: steps.collect::<R<_>>()?,
            limit: usize::try_from(arguments.int(3)).ok(),
        })
    }

    /// The new text, and whether a pattern matched.
    fn apply(&self, value: &Value) -> R<(Value, bool)> {
        let mut changed = ops::to_string(value)?.as_bytes().to_vec();
        let mut has_match = false;
        for (compiled, pattern, replacement) in &self.steps {
            let result = compiled.replace_limited(&changed, replacement.as_bytes(), self.limit);
            let (next, count) = searched(result, pattern)?;
            changed = next;
            has_match |= count > 0;
        }
        Ok((text(changed), has_match))
    }
}

/// `|preg_replace`.
pub fn replace(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let arguments = Arguments::new("PcreExtension::replace", arguments);
    let replacements = Replacements::new(&arguments, "preg_replace")?;
    match arguments.value(0) {
        Value::Null => Ok(Value::Null),
        Value::Array(values) => {
            let mut changed = PhpArray::new();
            for (key, value) in values.iter() {
                changed.insert(key.clone(), replacements.apply(value)?.0);
            }
            Ok(changed.into())
        }
        value => Ok(replacements.apply(value)?.0),
    }
}

/// `|preg_filter`: only the texts that a pattern matches. As in PHP, one text
/// without a match is an error.
pub fn filter(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let arguments = Arguments::new("PcreExtension::filter", arguments);
    let replacements = Replacements::new(&arguments, "preg_filter")?;
    match arguments.value(0) {
        Value::Null => Ok(Value::Null),
        Value::Array(values) => {
            let mut changed = PhpArray::new();
            for (key, value) in values.iter() {
                if let (value, true) = replacements.apply(value)? {
                    changed.insert(key.clone(), value);
                }
            }
            Ok(changed.into())
        }
        value => match replacements.apply(value)? {
            (value, true) => Ok(value),
            _ => Err(wrong(
                &ops::to_string(arguments.value(1))?.to_string_lossy(),
            )),
        },
    }
}

/// `|preg_split`.
pub fn split(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let arguments = Arguments::new("PcreExtension::split", arguments);
    let Some(value) = arguments.optional_text(0, "value")? else {
        return Ok(PhpArray::new().into());
    };
    let value = value.as_bytes();
    let pattern = arguments.text(1, "pattern")?;
    let all = searched(compile(&pattern)?.captures_all(value), &pattern)?;
    let mut pieces = Vec::with_capacity(all.len() + 1);
    let mut last = 0;
    for (start, end) in all.iter().filter_map(|groups| groups[0]) {
        pieces.push(text(value.get(last..start).unwrap_or_default()));
        last = end;
    }
    pieces.push(text(&value[last..]));
    Ok(PhpArray::list(pieces).into())
}
