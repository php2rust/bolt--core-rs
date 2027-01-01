//! What the functions and filters of the extension do in a template.

use php2rs_compatibility_tools::value::{PhpString, Value, ops};
use twig::runtime::{Call, R};

/// `str_rot13()` for one byte.
const fn rotate(byte: u8) -> u8 {
    match byte {
        b'a'..=b'm' | b'A'..=b'M' => byte + 13,
        b'n'..=b'z' | b'N'..=b'Z' => byte - 13,
        _ => byte,
    }
}

/// `rot13()`.
#[expect(
    clippy::needless_pass_by_value,
    reason = "compiled templates call all functions in one way"
)]
pub fn rot13(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let text = ops::to_string(arguments.first().unwrap_or(&Value::Null))?;
    let rotated: Vec<u8> = text.as_bytes().iter().copied().map(rotate).collect();
    Ok(PhpString::from(rotated).into())
}
