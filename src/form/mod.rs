//! Port of `src/Form`: the forms of the control panel, and the factory that
//! makes them.

use std::sync::Arc;

use php2rs_compatibility_tools::value::{PhpArray, Value};
use symfony_doctrine_bridge::validator::constraints::unique_entity::UniqueEntity;
use symfony_doctrine_bridge::validator::constraints::unique_entity_validator::UniqueEntityValidator;
use symfony_form::exception::Error;
use symfony_form::extension::core::core_extension::{CoreExtension, CoreLoader};
use symfony_form::extension::csrf::csrf_extension::csrf_extension;
use symfony_form::extension::http_foundation::http_foundation_extension::http_foundation_extension;
use symfony_form::extension::validator::validator_extension::validator_extension;
use symfony_form::form_factory_builder::FormFactoryBuilder;
use symfony_form::form_factory_interface::FormFactoryRef;
use symfony_form::form_interface::FormRef;
use symfony_form::form_type_interface::FormTypeRef;
use symfony_http_foundation::request_object::RequestObject;
use symfony_http_foundation::request_stack::RequestHandle;
use symfony_http_kernel::exception::Throwable;
use symfony_security_csrf::values::token_manager_value;
use symfony_translation_contracts::TranslatorInterface;
use symfony_validator::constraint::ConstraintRef;
use symfony_validator::constraint_validator_factory::{
    ConstraintValidatorFactory, ConstraintValidatorRef,
};
use symfony_validator::constraints::not_blank::{NotBlank, NotBlankOptions};
use symfony_validator::validation;
use symfony_validator::validator::ConstraintObject;

use crate::controller::throwable;
use crate::doctrine::registry::Registry;
use crate::services::Services;
use crate::validation::user::UserLoader;

pub mod login;
pub mod reset_password;
pub mod user;

/// `form.type_extension.csrf`: the domain of the messages of a form.
const DOMAIN: &str = "validators";

/// The forms of a request.
pub fn factory(services: &Services) -> Result<FormFactoryRef, Error> {
    let translator = services.shared_translator();
    let registry = Arc::new(Registry(Arc::clone(services.manager())));
    let unique: ConstraintValidatorRef = Arc::new(UniqueEntityValidator::new(registry));
    let validators = [(UniqueEntity::SERVICE.to_owned(), unique)];
    let mut validator = validation::create_validator_builder();
    validator
        .set_constraint_validator_factory(Arc::new(ConstraintValidatorFactory::new(validators)))
        .add_loader(Arc::new(UserLoader))
        .set_translator(Arc::clone(&translator))
        .set_translation_domain(Some(DOMAIN));
    let types: Vec<FormTypeRef> = vec![
        Arc::new(login::LoginType::new(services)),
        Arc::new(login::PasswordWithPreviewType),
        Arc::new(reset_password::RequestType::new(Arc::clone(&translator))),
        Arc::new(reset_password::ChangePasswordType::new(Arc::clone(
            &translator,
        ))),
        Arc::new(user::UserType),
    ];
    let csrf = token_manager_value(Arc::clone(services.csrf()));
    let core = CoreExtension::new(CoreLoader::new(None, None, Some(Arc::clone(&translator))));
    let mut builder = FormFactoryBuilder::new(false);
    builder
        .add_extension(Arc::new(core))
        .add_extension(Arc::new(http_foundation_extension()))
        .add_extension(Arc::new(csrf_extension(
            csrf,
            Some(Arc::clone(&translator)),
            Some(DOMAIN),
        )))
        .add_extension(Arc::new(validator_extension(
            validator.get_validator(),
            None,
            None,
            Some(translator),
        )?))
        .add_types(types);
    Ok(builder.get_form_factory())
}

/// An error of a form as the kernel takes it.
pub fn refused(error: &Error) -> Throwable {
    throwable(error.to_thrown())
}

/// `createForm()` and `handleRequest()`.
pub fn handled(
    services: &Services,
    request: &RequestHandle,
    form: &str,
    data: Value,
) -> Result<FormRef, Throwable> {
    let make = || {
        let form = services.forms()?.create(form, data, PhpArray::new())?;
        form.handle_request(&RequestObject::value(request.clone()))?;
        Ok(form)
    };
    make().map_err(|error| refused(&error))
}

/// `$form->isSubmitted() && $form->isValid()`.
pub fn is_accepted(form: &FormRef) -> Result<bool, Throwable> {
    let is_accepted = form.is_submitted() && form.is_valid().map_err(|error| refused(&error))?;
    Ok(is_accepted)
}

/// `$translator->trans()`: a message in the language of the request.
fn message(translator: &dyn TranslatorInterface, id: &str) -> Result<String, Error> {
    let message = translator.trans(Some(id.as_bytes()), &PhpArray::new(), None, None);
    let message = message.map_err(Error::php)?;
    Ok(message.to_string_lossy().into_owned())
}

/// `new NotBlank(['message' => …])`.
fn not_blank(message: String) -> ConstraintRef {
    Arc::new(NotBlank::new(NotBlankOptions {
        message: Some(message),
        ..NotBlankOptions::default()
    }))
}

/// The option `constraints` of a field.
fn constraints(constraints: impl IntoIterator<Item = ConstraintRef>) -> Value {
    PhpArray::list(constraints.into_iter().map(ConstraintObject::value)).into()
}
