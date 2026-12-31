//! Port of `src/Enum/Statuses.php` and `src/Enum/UserStatus.php`.

/// A visitor can read the record.
pub const PUBLISHED: &str = "published";
/// The record is not public any more, or not yet.
pub const HELD: &str = "held";
/// The record becomes public at its date of publication.
pub const TIMED: &str = "timed";
/// The record is not complete.
pub const DRAFT: &str = "draft";

/// All statuses of a record.
pub const ALL: [&str; 4] = [PUBLISHED, HELD, TIMED, DRAFT];

/// `Statuses::isValid()`.
pub fn is_valid(status: &str) -> bool {
    ALL.contains(&status)
}

/// The user can sign in.
pub const USER_ENABLED: &str = "enabled";
/// The user cannot sign in.
pub const USER_DISABLED: &str = "disabled";
