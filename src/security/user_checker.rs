//! Port of `src/Security/UserChecker.php`: a disabled user cannot sign in.

use symfony_security_core::Error;
use symfony_security_core::authentication::token::TokenRef;
use symfony_security_core::exception::{Class, Subclass};
use symfony_security_core::user::user_checker_interface::UserCheckerInterface;
use symfony_security_core::user::user_interface::UserRef;

use crate::security::user_entity;

/// `UserChecker`.
#[derive(Debug)]
pub(super) struct UserChecker;

/// The class of the error for a disabled user.
pub(super) const DISABLED: &str = "Bolt\\Exception\\DisabledUserLoginAttemptException";

/// `DisabledUserLoginAttemptException`.
pub(super) fn disabled() -> Error {
    let class = Class::Subclass(Box::new(Subclass {
        name: DISABLED,
        parent: Class::BadCredentials,
        interfaces: &[],
        message_key: Some("User is disabled."),
    }));
    Error::new(class, "")
}

impl UserCheckerInterface for UserChecker {
    fn check_pre_auth(&self, _user: &UserRef) -> Result<(), Error> {
        Ok(())
    }

    fn check_post_auth(&self, user: &UserRef, _token: Option<&TokenRef>) -> Result<(), Error> {
        let Some(user) = user_entity(user) else {
            return Ok(());
        };
        if user.is_enabled().map_err(Error::thrown)? {
            Ok(())
        } else {
            Err(disabled())
        }
    }
}
