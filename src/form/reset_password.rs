//! Port of `src/Form/ResetPasswordRequestFormType.php` and
//! `src/Form/ChangePasswordFormType.php`.

use std::any::Any;
use std::sync::Arc;

use php2rs_compatibility_tools::php_array;
use php2rs_compatibility_tools::value::PhpArray;
use symfony_form::exception::Error;
use symfony_form::extension::core::types::{email_type, password_type, repeated_type};
use symfony_form::form_builder_interface::{BuilderChild, FormBuilderInterface};
use symfony_form::form_type_interface::FormTypeInterface;
use symfony_translation_contracts::TranslatorInterface;
use symfony_validator::constraints::length::{Length, LengthOptions};

use crate::form::{constraints, message, not_blank};

/// The longest password that Symfony makes a hash of.
const LONGEST: i64 = 4096;
const SHORTEST: i64 = 6;

/// `ResetPasswordRequestFormType`.
pub struct RequestType(Arc<dyn TranslatorInterface>);

impl RequestType {
    /// `ResetPasswordRequestFormType::class`.
    pub const CLASS: &str = "Bolt\\Form\\ResetPasswordRequestFormType";

    pub(super) const fn new(translator: Arc<dyn TranslatorInterface>) -> Self {
        Self(translator)
    }
}

impl FormTypeInterface for RequestType {
    fn class(&self) -> &'static str {
        Self::CLASS
    }

    fn build_form(&self, builder: &dyn FormBuilderInterface, _: &PhpArray) -> Result<(), Error> {
        let no_address = not_blank(message(&*self.0, "form.empty_email")?);
        let placeholder = message(&*self.0, "placeholder.email")?;
        builder.add(
            BuilderChild::Name("email".to_owned()),
            Some(email_type::CLASS),
            php_array![
                "label" => "label.email",
                "constraints" => constraints([no_address]),
                "attr" => php_array!["placeholder" => placeholder],
            ],
        )?;
        Ok(())
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// `ChangePasswordFormType`.
pub struct ChangePasswordType(Arc<dyn TranslatorInterface>);

impl ChangePasswordType {
    /// `ChangePasswordFormType::class`.
    pub const CLASS: &str = "Bolt\\Form\\ChangePasswordFormType";

    pub(super) const fn new(translator: Arc<dyn TranslatorInterface>) -> Self {
        Self(translator)
    }
}

impl FormTypeInterface for ChangePasswordType {
    fn class(&self) -> &'static str {
        Self::CLASS
    }

    fn build_form(&self, builder: &dyn FormBuilderInterface, _: &PhpArray) -> Result<(), Error> {
        let text = |id| message(&*self.0, id);
        // `sprintf($message, '{{ limit }}')`.
        let too_short = text("reset_password.minimum_length")?.replacen("%s", "{{ limit }}", 1);
        let length = Length::new(LengthOptions {
            min: Some(SHORTEST),
            max: Some(LONGEST),
            min_message: Some(too_short),
            ..LengthOptions::default()
        })
        .map_err(|error| Error::php(error.to_thrown()))?;
        let no_password = not_blank(text("reset_password.enter_pwd")?);
        builder.add(
            BuilderChild::Name("plainPassword".to_owned()),
            Some(repeated_type::CLASS),
            php_array![
                "type" => password_type::CLASS,
                "first_options" => php_array![
                    "constraints" => constraints([no_password, Arc::new(length)]),
                    "label" => "label.new_password",
                ],
                "second_options" => php_array!["label" => "label.repeat_password"],
                "invalid_message" => text("reset_password.not_matching_pwds")?,
                "mapped" => false,
            ],
        )?;
        Ok(())
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}
