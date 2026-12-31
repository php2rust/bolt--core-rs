//! Port of `src/Command/ResetSecretCommand.php`.

use std::fs;
use std::path::Path;

use php2rs_compatibility_tools::value::random::random_bytes;
use php2rs_compatibility_tools::value::url::bin2hex;
use symfony_console::exception::Result;
use symfony_console::input::input::Input;
use symfony_console::output::output::OutputInterface;
use symfony_console::style::symfony_style::SymfonyStyle;
use symfony_filesystem::Filesystem;

use crate::console::{Context, Definition, FAILURE, SUCCESS, thrown};

/// The number of random bytes of a secret.
const LENGTH: i64 = 16;

pub(super) fn definitions() -> Vec<Definition> {
    vec![Definition {
        help: include_str!("help/reset_secret.txt"),
        ..Definition::new(
            "ResetSecret",
            "bolt:reset-secret",
            "Reset the APP_SECRET for this Bolt site.",
            reset,
        )
    }]
}

/// The text of a file `.env` with another secret.
fn with_secret(text: &str, secret: &str) -> String {
    const NAME: &str = "APP_SECRET=";
    let lines = text.split('\n').map(|line| match line.split_once(NAME) {
        Some((before, _)) => format!("{before}{NAME}{secret}"),
        None => line.to_owned(),
    });
    lines.collect::<Vec<_>>().join("\n")
}

/// Writes a new secret in `.env`.
fn store(file: &Path, secret: &str) -> std::result::Result<(), String> {
    let text = fs::read_to_string(file).map_err(|error| error.to_string())?;
    let path = file.to_string_lossy();
    Filesystem
        .dump_file(path.as_bytes(), with_secret(&text, secret).as_bytes())
        .map_err(|error| error.to_string())
}

/// `execute()`. When it fails, it does not say that it succeeded, as PHP does.
fn reset(
    context: &mut Context<'_>,
    input: &mut Input,
    output: &mut dyn OutputInterface,
) -> Result<i64> {
    let mut style = SymfonyStyle::new(input, output)?;
    let secret = bin2hex(&random_bytes(LENGTH).map_err(thrown)?);
    let secret = String::from_utf8_lossy(&secret);
    match store(&context.site.project_folder().join(".env"), &secret) {
        Ok(()) => {
            style.success(&["Secret replaced successfully!"])?;
            Ok(SUCCESS)
        }
        Err(error) => {
            style.error(&[&format!("Failed to replace APP_SECRET. {error}")])?;
            Ok(FAILURE)
        }
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::with_secret;

    #[rstest]
    #[case::value("A=1\nAPP_SECRET=old\nB=2\n", "A=1\nAPP_SECRET=new\nB=2\n")]
    #[case::empty("APP_SECRET=", "APP_SECRET=new")]
    #[case::none("A=1\n", "A=1\n")]
    fn replaces_the_secret(#[case] text: &str, #[case] expected: &str) {
        assert_eq!(with_secret(text, "new"), expected);
    }
}
