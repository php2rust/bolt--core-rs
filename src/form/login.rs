//! Port of `src/Form/LoginType.php` and
//! `src/Form/FieldTypes/PasswordWithPreviewType.php`.

use std::any::Any;
use std::sync::Arc;

use php2rs_compatibility_tools::php_array;
use php2rs_compatibility_tools::value::{PhpArray, Value};
use symfony_form::exception::Error;
use symfony_form::extension::core::types::{
    checkbox_type, hidden_type, password_type, text_type,
};
use symfony_form::form_builder_interface::{BuilderChild, FormBuilderInterface};
use symfony_form::form_type_interface::FormTypeInterface;
use symfony_http_foundation::request_stack::RequestStack;
use symfony_options_resolver::OptionsResolver;
use symfony_security_http::authentication::authentication_utils::AuthenticationUtils;
use symfony_translation_contracts::TranslatorInterface;

use crate::form::{option_error, constraints, not_blank};
use crate::services::Services;

/// The number of seconds in a day.
const DAY: i64 = 86_400;

/// `LoginType`.
pub struct LoginType {
    requests: RequestStack,
    translator: Arc<dyn TranslatorInterface>,
    remember_lifetime: i64,
}

impl LoginType {
    /// `LoginType::class`.
    pub const CLASS: &str = "Bolt\\Form\\LoginType";

    pub(super) fn new(services: &Services) -> Self {
        Self {
            requests: services.requests().clone(),
            translator: services.shared_translator(),
            remember_lifetime: services.remember_lifetime(),
        }
    }

    fn message(&self, id: &str) -> Result<String, Error> {
        let parameters = PhpArray::new();
        let message = self
            .translator
            .trans(Some(id.as_bytes()), &parameters, None, None);
        let message = message.map_err(Error::php)?;
        Ok(message.to_string_lossy().into_owned())
    }
}

impl FormTypeInterface for LoginType {
    fn class(&self) -> &'static str {
        Self::CLASS
    }

    fn build_form(&self, builder: &dyn FormBuilderInterface, _: &PhpArray) -> Result<(), Error> {
        let name = AuthenticationUtils::new(self.requests.clone());
        let name = name
            .get_last_username()
            .map_err(|error| Error::php(error.to_thrown()))?;
        let empty_name = not_blank(self.message("form.empty_username_email")?);
        let empty_password = not_blank(self.message("form.empty_password")?);
        builder.add(
            BuilderChild::Name("username".to_owned()),
            Some(text_type::CLASS),
            php_array![
                "label" => "label.username_or_email",
                "constraints" => constraints([empty_name]),
                "attr" => php_array!["placeholder" => "placeholder.username_or_email"],
                "data" => name,
            ],
        )?;
        builder.add(
            BuilderChild::Name("password".to_owned()),
            Some(PasswordWithPreviewType::CLASS),
            php_array![
                "label" => "label.password",
                "constraints" => constraints([empty_password]),
                "required" => false,
                "attr" => php_array!["placeholder" => "placeholder.password"],
            ],
        )?;
        let remember_me = BuilderChild::Name("remember_me".to_owned());
        if self.remember_lifetime > 0 {
            builder.add(
                remember_me,
                Some(checkbox_type::CLASS),
                php_array![
                    "label" => "label.remembermeduration",
                    "label_translation_parameters" =>
                        php_array!["%duration%" => self.remember_lifetime / DAY],
                    "required" => false,
                    "attr" => php_array!["checked" => "checked"],
                ],
            )?;
        } else {
            builder.add(remember_me, Some(hidden_type::CLASS), PhpArray::new())?;
        }
        Ok(())
    }

    fn configure_options(&self, resolver: &OptionsResolver) -> Result<(), Error> {
        resolver
            .set_defaults([
                ("csrf_protection", Value::Bool(true)),
                ("csrf_field_name", "_token".into()),
                ("csrf_token_id", "login_csrf_token".into()),
            ])
            .map(drop)
            .map_err(|error| option_error(&error))
    }

    fn get_block_prefix(&self) -> String {
        "login".to_owned()
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// `PasswordWithPreviewType`: a password with a button that shows it.
pub struct PasswordWithPreviewType;

impl PasswordWithPreviewType {
    /// `PasswordWithPreviewType::class`.
    pub const CLASS: &str = "Bolt\\Form\\FieldTypes\\PasswordWithPreviewType";
}

impl FormTypeInterface for PasswordWithPreviewType {
    fn class(&self) -> &'static str {
        Self::CLASS
    }

    /// PHP uses inheritance here; a parent type does the same, because each
    /// type also calls the methods of its parent.
    fn get_parent(&self) -> Option<String> {
        Some(password_type::CLASS.to_owned())
    }

    fn get_block_prefix(&self) -> String {
        "password_with_preview".to_owned()
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}
