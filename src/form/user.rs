//! Port of `src/Form/UserType.php`: the form for a user.

use std::any::Any;

use php2rs_compatibility_tools::php_array;
use php2rs_compatibility_tools::value::object::Closure;
use php2rs_compatibility_tools::value::{PhpArray, Value};
use symfony_form::exception::Error;
use symfony_form::extension::core::types::{
    choice_type, email_type, password_type, text_type, textarea_type,
};
use symfony_form::form_builder_interface::{BuilderChild, FormBuilderInterface};
use symfony_form::form_interface::form_of;
use symfony_form::form_type_interface::FormTypeInterface;
use symfony_options_resolver::OptionsResolver;

use crate::entity::{Entity, Outcome, User, status};
use crate::locale::{self, Choice};
use crate::site;
use crate::support::arr;
use crate::support::collection::wrap;
use crate::validation::user::{ADD, EDIT, EDIT_WITHOUT_PASSWORD};

/// `UserType`.
pub struct UserType;

impl UserType {
    /// `UserType::class`.
    pub const CLASS: &str = "Bolt\\Form\\UserType";
}

/// The locales of the site, by the text that describes them.
fn locales() -> Outcome<PhpArray> {
    let mut choices = PhpArray::new();
    for locale in locale::list(Choice::All)? {
        let text = |name| arr::text_of(&locale, name);
        let description = format!(
            "{} {} ({}, {})",
            text("emoji"),
            text("name"),
            text("localizedname"),
            text("code")
        );
        choices.insert(description, text("code").into());
    }
    Ok(choices)
}

/// The group of constraints for the user in the form.
fn validation_group(form: &Value) -> Outcome<Value> {
    let data = form_of(form).map(|form| form.get_data()).transpose();
    let data = data.map_err(|error| error.to_thrown())?.unwrap_or_default();
    let Some(user) = User::of_value(&data) else {
        return Ok(EDIT.into());
    };
    let password = user.read("plainPassword")?;
    let group = if user.id()?.is_null() {
        ADD
    } else if !password.is_null() && arr::text(&password).is_empty() {
        EDIT_WITHOUT_PASSWORD
    } else {
        EDIT
    };
    Ok(group.into())
}

/// Whether the user who is signed in may change the role and the status.
fn may_change_access(options: &PhpArray) -> Outcome<bool> {
    if arr::isset(options, "is_profile_edit").is_some_and(Value::is_truthy) {
        return Ok(false);
    }
    let services = site::current()?.services()?;
    Ok(services.is_granted("user:add", &Value::Null)?
        || services.is_granted("user:delete", &Value::Null)?)
}

impl FormTypeInterface for UserType {
    fn class(&self) -> &'static str {
        Self::CLASS
    }

    fn build_form(
        &self,
        builder: &dyn FormBuilderInterface,
        options: &PhpArray,
    ) -> Result<(), Error> {
        let option = |name| arr::isset(options, name).cloned().unwrap_or_default();
        let is_new = option("require_username").is_truthy();
        let locale = option("default_locale");
        let site = site::current().map_err(Error::php)?;
        let avatar = |name: &str| {
            let value = site.config().get(&format!("general/user_avatar/{name}"));
            value.map_or(Value::Null, wrap)
        };
        let fields = [
            (
                "username",
                text_type::CLASS,
                php_array!["required" => is_new, "disabled" => !is_new, "empty_data" => ""],
            ),
            (
                "displayName",
                text_type::CLASS,
                php_array!["empty_data" => ""],
            ),
            (
                "plainPassword",
                password_type::CLASS,
                php_array![
                    "always_empty" => false,
                    "attr" => php_array!["suggested_password" => option("suggested_password")],
                    "required" => option("require_password").is_truthy(),
                    "empty_data" => "",
                ],
            ),
            ("email", email_type::CLASS, php_array!["empty_data" => ""]),
            (
                "locale",
                choice_type::CLASS,
                php_array![
                    "choices" => locales().map_err(Error::php)?,
                    "empty_data" => locale.clone(),
                    "attr" => php_array!["default_locale" => locale],
                ],
            ),
            (
                "avatar",
                text_type::CLASS,
                php_array![
                    "required" => false,
                    "attr" => php_array![
                        "upload_path" => avatar("upload_path"),
                        "extensions_allowed" => avatar("extensions_allowed"),
                    ],
                ],
            ),
            (
                "about",
                textarea_type::CLASS,
                php_array!["required" => false],
            ),
        ];
        let add = |name: &str, class: &str, options| {
            let child = BuilderChild::Name(name.to_owned());
            builder.add(child, Some(class), options).map(drop)
        };
        for (name, class, options) in fields {
            add(name, class, options)?;
        }
        if may_change_access(options).map_err(Error::php)? {
            add(
                "roles",
                choice_type::CLASS,
                php_array!["choices" => arr::cast(&option("roles")), "multiple" => true],
            )?;
            let statuses = [status::USER_ENABLED, status::USER_DISABLED].map(Value::from);
            add(
                "status",
                choice_type::CLASS,
                php_array!["choices" => PhpArray::list(statuses)],
            )?;
        }
        Ok(())
    }

    fn configure_options(&self, resolver: &OptionsResolver) -> Result<(), Error> {
        let group = Closure::throwing_object(|arguments| {
            validation_group(arguments.first().unwrap_or(&Value::Null))
        });
        resolver
            .set_defaults([
                ("data_class", User::CLASS.into()),
                ("suggested_password", "".into()),
                ("roles", "".into()),
                ("require_username", "".into()),
                ("require_password", "".into()),
                ("default_locale", "".into()),
                ("is_profile_edit", Value::Bool(false)),
            ])
            .and_then(|resolver| resolver.set_defaults([("validation_groups", group)]))
            .map(drop)
            .map_err(Error::from)
    }

    fn get_block_prefix(&self) -> String {
        "user".to_owned()
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}
