//! Port of `ResetPasswordHelper.php` and the generators of
//! `symfonycasts/reset-password-bundle`, with
//! `src/Repository/ResetPasswordRequestRepository.php`: the links with which
//! a user can choose another password.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use php2rs_compatibility_tools::date::DateTimeImmutable;
use php2rs_compatibility_tools::date::object::date_of;
use php2rs_compatibility_tools::hash::{Output, hash_equals, hash_hmac};
use php2rs_compatibility_tools::value::random::random_bytes;
use php2rs_compatibility_tools::value::{PhpArray, PhpObject, Thrown, Value, php_array};
use php2rs_doctrine_orm::run_now::run_now;

use crate::entity::{Entity, Outcome, ResetPasswordRequest, User};
use crate::repository::reset_password_request as requests;
use crate::services::Services;
use crate::support::arr;

/// A link that a user gets by mail: `ResetPasswordToken`.
#[derive(Debug)]
pub struct ResetToken {
    /// The text in the link.
    pub token: String,
    expires: Value,
}

impl PhpObject for ResetToken {
    fn class(&self) -> &'static str {
        "SymfonyCasts\\Bundle\\ResetPassword\\Model\\ResetPasswordToken"
    }

    fn properties(&self) -> PhpArray {
        PhpArray::new()
    }

    fn methods(&self) -> Vec<String> {
        [
            "getToken",
            "getExpiresAt",
            "getExpirationMessageKey",
            "getExpirationMessageData",
        ]
        .map(str::to_owned)
        .to_vec()
    }

    fn call_method(&self, name: &str, _: &[Value]) -> Option<Result<Value, Thrown>> {
        Some(Ok(match name.to_ascii_lowercase().as_str() {
            "gettoken" => self.token.as_str().into(),
            "getexpiresat" => self.expires.clone(),
            "getexpirationmessagekey" => "%count% hour|%count% hours".into(),
            "getexpirationmessagedata" => php_array!["%count%" => LIFETIME / HOUR].into(),
            _ => return None,
        }))
    }
}

const HOUR: i64 = 3600;
/// The option `lifetime`: for how many seconds a link works.
pub const LIFETIME: i64 = HOUR;
/// The option `throttle_limit`: the seconds between two links for a user.
const THROTTLE_TIME: i64 = HOUR;
/// The length of each of the two parts of a token.
const PART_LENGTH: usize = 20;

/// Why a user gets no link, or cannot use it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// `TooManyPasswordRequestsException`.
    TooManyRequests,
    /// `InvalidResetPasswordTokenException`.
    InvalidToken,
    /// `ExpiredResetPasswordTokenException`.
    ExpiredToken,
}

impl Refusal {
    /// `getReason()`: the text for the user, before its translation.
    pub const fn reason(self) -> &'static str {
        match self {
            Self::TooManyRequests => {
                "You have already requested a reset password email. \
                 Please check your email or try again soon."
            }
            Self::InvalidToken => {
                "The reset password link is invalid. Please try to reset your password again."
            }
            Self::ExpiredToken => {
                "The link in your email is expired. Please try to reset your password again."
            }
        }
    }
}

/// `ResetPasswordRandomGenerator`: letters and digits.
fn random_text() -> Outcome<String> {
    let mut text = String::new();
    while text.len() < PART_LENGTH {
        let missing = PART_LENGTH - text.len();
        let bytes = random_bytes(i64::try_from(missing).unwrap_or_default())?;
        let encoded = STANDARD.encode(bytes);
        text.extend(
            encoded
                .chars()
                .filter(char::is_ascii_alphanumeric)
                .take(missing),
        );
    }
    Ok(text)
}

/// `ResetPasswordTokenGenerator::getHashedToken()`: what the database has
/// instead of the secret part of a token.
fn hashed(secret: &str, verifier: &str, user: &User, expires: i64) -> Outcome<String> {
    // `getUserIdentifier()` gives the id as a text.
    let id = arr::text(&user.id()?);
    let data = serde_json::json!([verifier, id, expires]).to_string();
    let hash = hash_hmac(b"sha256", data.as_bytes(), secret.as_bytes(), Output::Binary)?;
    Ok(STANDARD.encode(&*hash))
}

fn expiry(request: &ResetPasswordRequest) -> Outcome<i64> {
    let date = date_of(&request.read("expiresAt")?);
    Ok(date.map_or(0, |date| date.get_timestamp()))
}

/// Whether the user got a link a short time ago.
fn is_throttled(services: &Services, user: &User, now: i64) -> Outcome<bool> {
    let Some(last) = requests::last_of(services.manager(), user)? else {
        return Ok(false);
    };
    let requested = date_of(&last.read("requestedAt")?);
    let requested = requested.map_or(0, |date| date.get_timestamp());
    Ok(expiry(&last)? > now && requested + THROTTLE_TIME > now)
}

/// `generateResetToken()`: the token for a link that the user gets by mail.
pub fn generate_token(services: &Services, user: &User) -> Outcome<Result<ResetToken, Refusal>> {
    let manager = services.manager();
    requests::remove_expired(manager)?;
    let now = DateTimeImmutable::now();
    if is_throttled(services, user, now.get_timestamp())? {
        return Ok(Err(Refusal::TooManyRequests));
    }
    let expires = now.set_timestamp(now.get_timestamp() + LIFETIME);
    let (verifier, selector) = (random_text()?, random_text()?);
    let hash = hashed(
        services.secret(),
        &verifier,
        user,
        expires.get_timestamp(),
    )?;
    let expires = Value::new_object(expires);
    let request = ResetPasswordRequest::make(&[
        user.value(),
        expires.clone(),
        selector.as_str().into(),
        hash.into(),
    ])?;
    manager.persist(request.object())?;
    run_now(manager.flush())?;
    let token = format!("{selector}{verifier}");
    Ok(Ok(ResetToken { token, expires }))
}

/// `validateTokenAndFetchUser()`.
pub fn user_of(services: &Services, token: &str) -> Outcome<Result<User, Refusal>> {
    let manager = services.manager();
    requests::remove_expired(manager)?;
    let parts = (token.len() == 2 * PART_LENGTH)
        .then(|| token.split_at_checked(PART_LENGTH))
        .flatten();
    let Some((selector, verifier)) = parts else {
        return Ok(Err(Refusal::InvalidToken));
    };
    let Some(request) = requests::by_selector(manager, selector)? else {
        return Ok(Err(Refusal::InvalidToken));
    };
    let expires = expiry(&request)?;
    if expires <= DateTimeImmutable::now().get_timestamp() {
        return Ok(Err(Refusal::ExpiredToken));
    }
    let user = User::of_value(&request.read("user")?)
        .ok_or_else(|| Thrown::new("LogicException", "The request has no user", 0))?;
    let expected = arr::text(&request.read("hashedToken")?);
    let hash = hashed(services.secret(), verifier, &user, expires)?;
    if hash_equals(expected.as_bytes(), hash.as_bytes()) {
        Ok(Ok(user))
    } else {
        Ok(Err(Refusal::InvalidToken))
    }
}
