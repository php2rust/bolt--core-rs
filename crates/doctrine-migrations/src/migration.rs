//! The SQL file of a migration, `Version20260102030405.sql`:
//!
//! ```sql
//! -- description: Add the titles of the media
//! -- transactional: no
//!
//! -- up
//! ALTER TABLE media ADD title VARCHAR(191) DEFAULT NULL;
//!
//! -- down
//! ALTER TABLE media DROP title;
//! ```
//!
//! The two first lines are optional: a migration has a transaction when the
//! file does not say `no`. A quote in a text is written as two quotes.
//! Port of `AbstractMigration.php`, `FilesystemMigrationsRepository.php` and
//! `Finder/GlobFinder.php`.

use std::io::{Error, ErrorKind};
use std::path::Path;
use std::{fs, mem};

use crate::exception::runtime;
use crate::{Configuration, Result};

/// One version of the database.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Migration {
    /// The full name, such as `DoctrineMigrations\Version20260102030405`.
    pub version: String,
    /// `getDescription()`.
    pub description: String,
    /// `isTransactional()`.
    pub transactional: bool,
    /// The statements of `up()`.
    pub up: Vec<String>,
    /// The statements of `down()`.
    pub down: Vec<String>,
}

/// The part of the file that a line is in.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    Head,
    Up,
    Down,
}

impl Migration {
    /// Reads the text of an SQL file.
    pub fn parse(version: impl Into<String>, text: &str) -> Self {
        let mut migration = Self {
            version: version.into(),
            description: String::new(),
            transactional: true,
            up: Vec::new(),
            down: Vec::new(),
        };
        let mut section = Section::Head;
        let (mut up, mut down) = (String::new(), String::new());
        for line in text.lines() {
            let comment = line.strip_prefix("--").map(str::trim);
            match (comment, section) {
                (Some("up"), _) => section = Section::Up,
                (Some("down"), _) => section = Section::Down,
                (Some(comment), Section::Head) => {
                    if let Some(description) = comment.strip_prefix("description:") {
                        description.trim().clone_into(&mut migration.description);
                    } else if let Some(answer) = comment.strip_prefix("transactional:") {
                        migration.transactional = answer.trim() != "no";
                    }
                }
                (None, Section::Head) => {}
                (_, Section::Up) => up.extend([line, "\n"]),
                (_, Section::Down) => down.extend([line, "\n"]),
            }
        }
        migration.up = statements(&up);
        migration.down = statements(&down);
        migration
    }
}

/// Splits SQL at each semicolon that is not in a text, a name or a comment.
fn statements(sql: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut statement = String::new();
    // The characters that end the text or the name where the reader is.
    let mut end: Option<&str> = None;
    let mut rest = sql;
    while let Some(character) = rest.chars().next() {
        if let Some(wanted) = end {
            let step = if rest.starts_with(wanted) {
                end = None;
                wanted.len()
            } else {
                character.len_utf8()
            };
            let (text, after) = rest.split_at(step);
            statement.push_str(text);
            rest = after;
            continue;
        }
        if rest.starts_with("--") {
            rest = rest.split_once('\n').map_or("", |(_, after)| after);
            continue;
        }
        if let Some(comment) = rest.strip_prefix("/*") {
            rest = comment.split_once("*/").map_or("", |(_, after)| after);
            continue;
        }
        end = ["'", "\"", "`", "$$"]
            .into_iter()
            .find(|quote| rest.starts_with(*quote));
        let (text, after) = rest.split_at(end.map_or_else(|| character.len_utf8(), str::len));
        rest = after;
        if text == ";" {
            found.push(mem::take(&mut statement));
        } else {
            statement.push_str(text);
        }
    }
    found.push(statement);
    let found = found.iter().map(|statement| statement.trim().to_owned());
    found.filter(|statement| !statement.is_empty()).collect()
}

/// All migrations of a folder, in the order of their versions.
pub fn all(configuration: &Configuration) -> Result<Vec<Migration>> {
    let folder = &configuration.folder;
    let read = |error: &Error| {
        let folder = folder.display();
        runtime(format!(
            "Cannot read the migrations in \"{folder}\": {error}"
        ))
    };
    let entries = match fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(read(&error)),
    };
    let mut migrations = Vec::new();
    for entry in entries {
        let path = entry.map_err(|error| read(&error))?.path();
        let Some(name) = version_name(&path) else {
            continue;
        };
        let text = fs::read_to_string(&path).map_err(|error| read(&error))?;
        let version = format!("{}\\{name}", configuration.namespace);
        migrations.push(Migration::parse(version, &text));
    }
    migrations.sort_by(|a, b| a.version.cmp(&b.version));
    Ok(migrations)
}

/// The name of the version in a file with the name `Version*.sql`.
fn version_name(path: &Path) -> Option<&str> {
    let name = path.file_stem()?.to_str()?;
    let is_migration = path.extension()? == "sql" && name.starts_with("Version");
    is_migration.then_some(name)
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::{Migration, statements};

    #[rstest]
    #[case::two("SELECT 1; SELECT 2;", &["SELECT 1", "SELECT 2"])]
    #[case::no_end("SELECT 1", &["SELECT 1"])]
    #[case::lines("SELECT\n  1;\n\nSELECT 2;\n", &["SELECT\n  1", "SELECT 2"])]
    #[case::in_text("SELECT 'a;b', 2;", &["SELECT 'a;b', 2"])]
    #[case::quote_in_text("SELECT 'it''s;' ; SELECT 2", &["SELECT 'it''s;'", "SELECT 2"])]
    #[case::in_name("SELECT \"a;b\", `c;d`;", &["SELECT \"a;b\", `c;d`"])]
    #[case::body("DO $$ BEGIN; END; $$; SELECT 1", &["DO $$ BEGIN; END; $$", "SELECT 1"])]
    #[case::comment("SELECT 1; -- a; b\nSELECT 2;", &["SELECT 1", "SELECT 2"])]
    #[case::not_ascii("SELECT 'é;ü'; SELECT 'ß'", &["SELECT 'é;ü'", "SELECT 'ß'"])]
    #[case::nothing(" ; -- nothing\n", &[])]
    fn splits_statements(#[case] sql: &str, #[case] expected: &[&str]) {
        assert_eq!(statements(sql), expected);
    }

    #[test]
    fn reads_all_parts() {
        let text = "-- Text\n-- description: A title\n-- transactional: no\n\n-- up\nA;\nB;\n\n-- down\nC;\n";
        let expected = Migration {
            version: "X\\Version1".to_owned(),
            description: "A title".to_owned(),
            transactional: false,
            up: vec!["A".to_owned(), "B".to_owned()],
            down: vec!["C".to_owned()],
        };
        assert_eq!(Migration::parse("X\\Version1", text), expected);
    }
}
