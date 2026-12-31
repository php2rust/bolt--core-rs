//! The constraints of `src/Entity/User.php`: the attributes `#[Assert\…]` and
//! `#[UniqueEntity]`.

use std::sync::Arc;

use symfony_doctrine_bridge::validator::constraints::unique_entity::UniqueEntity;
use symfony_doctrine_bridge::validator::constraints::unique_entity_validator::UniqueEntityValidator;
use symfony_validator::constraint::ConstraintRef;
use symfony_validator::constraint_validator_factory::{
    ConstraintValidatorFactory, ConstraintValidatorRef,
};
use symfony_validator::constraints::email::{Email, EmailOptions};
use symfony_validator::constraints::length::{Length, LengthOptions};
use symfony_validator::constraints::not_blank::{NotBlank, NotBlankOptions};
use symfony_validator::constraints::regex::{Regex, RegexOptions};
use symfony_validator::constraints::{Common, Normalizer};
use symfony_validator::exception::Error;
use symfony_validator::mapping::class_metadata::ClassMetadata;
use symfony_validator::mapping::loader::LoaderInterface;
use symfony_validator::validation;
use symfony_validator::validator::recursive_validator::RecursiveValidator;

use crate::doctrine::registry::Registry;
use crate::entity::{Entity, User};
use crate::services::Services;
use crate::validation::DOMAIN;

/// The group for a new user.
pub const ADD: &str = "add_user";
/// The group for a user who gets a new password.
pub const EDIT: &str = "edit_user";
/// The group for a user who keeps the password.
pub const EDIT_WITHOUT_PASSWORD: &str = "edit_user_without_pw";
/// The groups of all forms for a user.
const ALL: [&str; 3] = [ADD, EDIT, EDIT_WITHOUT_PASSWORD];

/// Reads the constraints of a user.
pub struct UserLoader;

impl LoaderInterface for UserLoader {
    fn load_class_metadata(&self, metadata: &mut ClassMetadata) -> Result<bool, Error> {
        if metadata.get_class_name() != User::CLASS {
            return Ok(false);
        }
        for (field, message) in [
            ("email", "user.duplicate_email"),
            ("username", "user.duplicate_username"),
        ] {
            let mut unique = UniqueEntity::with_common(field.into(), groups(&ALL));
            message.clone_into(&mut unique.message);
            metadata.add_constraint(Arc::new(unique))?;
        }
        for (property, constraints) in properties()? {
            metadata.add_property_constraints(property, constraints)?;
        }
        Ok(true)
    }
}

/// `ValidatorInterface` of the site: checks users.
pub fn validator(services: &Services) -> Arc<RecursiveValidator> {
    let registry = Arc::new(Registry(Arc::clone(services.manager())));
    let unique: ConstraintValidatorRef = Arc::new(UniqueEntityValidator::new(registry));
    let validators = [(UniqueEntity::SERVICE.to_owned(), unique)];
    let mut builder = validation::create_validator_builder();
    builder
        .set_constraint_validator_factory(Arc::new(ConstraintValidatorFactory::new(validators)))
        .add_loader(Arc::new(UserLoader))
        .set_translator(services.shared_translator())
        .set_translation_domain(Some(DOMAIN));
    builder.get_validator()
}

/// The constraints of the properties.
fn properties() -> Result<[(&'static str, Vec<ConstraintRef>); 4], Error> {
    let name_message = "user.not_valid_display_name";
    let display_name: Vec<ConstraintRef> = vec![
        not_blank(Some(name_message), groups(&ALL)),
        Arc::new(Length::new(LengthOptions {
            min_message: Some(name_message.to_owned()),
            ..length(2, Some(50), &ALL)
        })?),
    ];
    let username: Vec<ConstraintRef> = vec![
        not_blank(None, groups(&[ADD])),
        Arc::new(Length::new(length(2, Some(50), &[ADD]))?),
        Arc::new(Regex::new(RegexOptions {
            pattern: Some("/^[a-z0-9_]+$/".to_owned()),
            message: Some("user.username_invalid_characters".to_owned()),
            common: groups(&[ADD]),
            ..RegexOptions::default()
        })?),
    ];
    let email: Vec<ConstraintRef> = vec![
        not_blank(None, Common::default()),
        Arc::new(Email::new(EmailOptions {
            message: Some("user.not_valid_email".to_owned()),
            common: groups(&ALL),
            ..EmailOptions::default()
        })?),
    ];
    let password: Vec<ConstraintRef> = vec![Arc::new(Length::new(LengthOptions {
        min_message: Some("user.not_valid_password".to_owned()),
        ..length(6, None, &[ADD, EDIT])
    })?)];
    Ok([
        ("displayName", display_name),
        ("username", username),
        ("email", email),
        ("plainPassword", password),
    ])
}

fn groups(names: &[&str]) -> Common {
    Common {
        groups: Some(names.iter().map(|&name| name.to_owned()).collect()),
        ..Common::default()
    }
}

fn length(min: i64, max: Option<i64>, names: &[&str]) -> LengthOptions {
    LengthOptions {
        min: Some(min),
        max,
        common: groups(names),
        ..LengthOptions::default()
    }
}

/// A value that has more than white space.
fn not_blank(message: Option<&str>, common: Common) -> ConstraintRef {
    Arc::new(NotBlank::new(NotBlankOptions {
        message: message.map(str::to_owned),
        normalizer: Some(Normalizer::trim()),
        common,
        ..NotBlankOptions::default()
    }))
}
