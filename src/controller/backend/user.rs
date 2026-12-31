//! Port of `UserController.php` and `UserEditController.php` in
//! `src/Controller/Backend`: the list of users, and the form for a user.

use php2rs_compatibility_tools::value::{PhpArray, Value, ops, php_array};
use php2rs_doctrine_orm::run_now::run_now;
use symfony_form::form_interface::FormRef;
use symfony_form::form_view::own_view_object;
use symfony_http_foundation::request_stack::RequestHandle;
use symfony_http_kernel::controller::Parameter;
use symfony_http_kernel::controller_resolver::Class;
use symfony_http_kernel::exception::Throwable;

use crate::controller::backend::{deny_access_unless_granted, page, services};
use crate::controller::{
    Arguments, BACKEND_ZONE, Page, action, add_flash, class as class_of, clean_parameter,
    not_found, page_number, parameter, redirect_to_route, throwable, validate_csrf,
};
use crate::entity::{Entity, Outcome, User, status};
use crate::events::UserEvent;
use crate::form::user::UserType;
use crate::form::{is_accepted, refused};
use crate::repository::{self, Pager};
use crate::services::Services;
use crate::site;
use crate::support::str::generate_password;
use crate::support::{arr, json};

/// The number of users on a page of the list.
const PER_PAGE: i64 = 20;
/// The id of the token for the links that change a user.
const TOKEN: &str = "useredit";

pub(super) fn classes() -> [Class; 2] {
    let class = |name: &str, methods| {
        let name = format!("Bolt\\Controller\\Backend\\{name}Controller");
        class_of(&name, Some(BACKEND_ZONE), methods)
    };
    let id = || vec![Parameter::new("id")];
    let users = action("users", Vec::new(), |arguments| {
        users(&arguments.request()?)
    });
    let edit = [
        action("add", Vec::new(), |arguments| add(&arguments.request()?)),
        action("editProfile", Vec::new(), |arguments| {
            deny_access_unless_granted("editprofile", &Value::Null)?;
            let user = services()?.user();
            let user = user.ok_or_else(|| not_found("There is no user"))?;
            edit(&arguments.request()?, &user, Edit::Profile)
        }),
        action("edit", id(), |arguments| {
            let user = user(arguments)?;
            deny_access_unless_granted("user:edit", &Value::Null)?;
            edit(&arguments.request()?, &user, Edit::User)
        }),
        action("status", id(), |arguments| {
            change_status(&arguments.request()?, &user(arguments)?)
        }),
        action("delete", id(), |arguments| {
            delete(&arguments.request()?, &user(arguments)?)
        }),
    ];
    [
        class("User", vec![users]),
        class("UserEdit", Vec::from(edit)),
    ]
}

/// The user that `id` in the path names: `EntityValueResolver`.
fn user(arguments: &Arguments<'_>) -> Result<User, Throwable> {
    let id = ops::to_int(arguments.value(1));
    let services = services()?;
    let found = repository::user::by_id(services.manager(), id).map_err(throwable)?;
    found.ok_or_else(|| {
        not_found(
            "\"Bolt\\Entity\\User\" object not found by \
             \"Symfony\\Bridge\\Doctrine\\ArgumentResolver\\EntityValueResolver\".",
        )
    })
}

/// `UserController::users()`.
fn users(request: &RequestHandle) -> Page {
    deny_access_unless_granted("user:list", &Value::Null)?;
    let parameters = found_users(request).map_err(throwable)?;
    page("@bolt/users/listing.html.twig", parameters)
}

fn found_users(request: &RequestHandle) -> Outcome<PhpArray> {
    let services = site::current()?.services()?;
    let is_given = |name| parameter(request, name).is_some_and(|value| value.is_truthy());
    let text = |name| clean_parameter(request, name);
    let order = if is_given("sortBy") {
        text("sortBy")?.unwrap_or_default()
    } else {
        "username".to_owned()
    };
    let like = if is_given("filter") {
        format!("%{}%", text("filter")?.unwrap_or_default())
    } else {
        String::new()
    };
    let users = repository::user::search(services.manager(), &like, &order)?;
    let users = PhpArray::list(users.iter().map(Entity::value));
    let users = Pager::of_array(&users, page_number(request)?, PER_PAGE)?;
    let shown = |name| -> Outcome<Value> { Ok(text(name)?.map_or(Value::Null, Value::from)) };
    Ok(php_array![
        "title" => "controller.user.title",
        "subtitle" => "controller.user.subtitle",
        "users" => Value::new_object(users),
        "sortBy" => shown("sortBy")?,
        "filterValue" => shown("filter")?,
    ])
}

/// Who changes a user.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Edit {
    /// The user, on the page of the profile.
    Profile,
    /// Another user, who may do that.
    User,
}

/// The value of a field that has JSON.
fn decoded(form: &PhpArray, name: &str) -> Value {
    json::decode_any(arr::text_of(form, name).as_bytes()).unwrap_or_default()
}

/// The first entry of a list in JSON, as `json_decode($json)[0]`.
fn first(form: &PhpArray, name: &str) -> Value {
    let list = arr::cast(&decoded(form, name));
    list.get(&0.into()).cloned().unwrap_or_default()
}

/// The form of the request, `None` when it has none.
fn submitted(request: &RequestHandle) -> Option<PhpArray> {
    let form = request.with(|request| request.request().all().clone());
    let form = arr::cast(arr::isset(&form, "user")?);
    (!form.is_empty()).then_some(form)
}

/// The file in the field of the avatar.
fn avatar(form: &PhpArray) -> Value {
    let avatar = arr::part(form, "avatar");
    arr::isset(&avatar, "filename").cloned().unwrap_or_default()
}

/// The roles in `permissions.yaml` that a user can get.
fn assignable_roles() -> Outcome<PhpArray> {
    let roles = site::current()?
        .config()
        .get("permissions/assignable_roles");
    let roles = arr::cast(&roles.unwrap_or_default());
    let mut choices = PhpArray::new();
    for role in roles.values().map(arr::text) {
        choices.insert(role.clone(), role.into());
    }
    Ok(choices)
}

/// `createForm()`.
fn form(services: &Services, user: &User, options: &PhpArray) -> Result<FormRef, Throwable> {
    let make = || -> Outcome<PhpArray> {
        let own = php_array![
            "suggested_password" => generate_password()?,
            "roles" => assignable_roles()?,
            "default_locale" => site::current()?.default_locale(),
        ];
        Ok(PhpArray::merge(&[&own, options]))
    };
    let options = make().map_err(throwable)?;
    let forms = services.forms().map_err(|error| refused(&error))?;
    forms
        .create(UserType::CLASS, user.value(), options)
        .map_err(|error| refused(&error))
}

/// `add()`.
fn add(request: &RequestHandle) -> Page {
    deny_access_unless_granted("user:add", &Value::Null)?;
    let services = services()?;
    let user = User::new().map_err(throwable)?;
    services.dispatch(&mut UserEvent::new(user.clone()), UserEvent::ON_ADD)?;
    let options = php_array!["require_username" => true, "require_password" => true];
    let form = form(&services, &user, &options)?;
    if let Some(mut data) = submitted(request) {
        data.insert("roles", decoded(&data, "roles"));
        for name in ["locale", "status"] {
            data.insert(name, first(&data, name));
        }
        data.insert("avatar", avatar(&data));
        form.submit(data.into(), true)
            .map_err(|error| refused(&error))?;
    }
    finish(request, &form, &user, "add", "bolt_users")
}

/// `handleEdit()`.
fn edit(request: &RequestHandle, user: &User, kind: Edit) -> Page {
    let services = services()?;
    services.dispatch(&mut UserEvent::new(user.clone()), UserEvent::ON_EDIT)?;
    let submitted = submitted(request);
    let has_password = submitted
        .as_ref()
        .is_some_and(|data| !arr::is_empty(data, "plainPassword"));
    let options = php_array![
        "require_username" => false,
        "require_password" => has_password,
        "is_profile_edit" => kind == Edit::Profile,
    ];
    let form = form(&services, user, &options)?;
    if let Some(mut data) = submitted {
        // The field of the name is disabled, so the request does not have it.
        data.insert("username", user.identifier().map_err(throwable)?.into());
        data.insert("locale", first(&data, "locale"));
        if !arr::is_empty(&data, "status") {
            data.insert("status", first(&data, "status"));
        }
        if !arr::is_empty(&data, "roles") {
            data.insert("roles", decoded(&data, "roles"));
        }
        data.insert("avatar", avatar(&data));
        form.submit(data.into(), true)
            .map_err(|error| refused(&error))?;
    }
    let next = match kind {
        Edit::Profile => "bolt_profile_edit",
        Edit::User => "bolt_users",
    };
    finish(request, &form, user, "edit", next)
}

/// Stores the user of a form without errors; else shows the form.
fn finish(
    request: &RequestHandle,
    form: &FormRef,
    user: &User,
    template: &str,
    next: &str,
) -> Page {
    if is_accepted(form)? {
        store(&*services()?, user)?;
        add_flash(request, "success", "user.updated_profile")?;
        return redirect_to_route(next, PhpArray::new());
    }
    let view = form.create_view(None).map_err(|error| refused(&error))?;
    page(
        &format!("@bolt/users/{template}.html.twig"),
        php_array!["userForm" => own_view_object(&view)],
    )
}

/// `handleValidFormSubmit()`.
fn store(services: &Services, user: &User) -> Result<(), Throwable> {
    let password = user.read("plainPassword").map_err(throwable)?;
    if password.is_truthy() {
        services
            .set_password(user, &arr::text(&password))
            .map_err(throwable)?;
        user.write("plainPassword", Value::Null)
            .map_err(throwable)?;
    }
    services.dispatch(&mut UserEvent::new(user.clone()), UserEvent::ON_PRE_SAVE)?;
    let manager = services.manager();
    manager.persist(user.object()).map_err(throwable)?;
    run_now(manager.flush()).map_err(throwable)?;
    services.dispatch(&mut UserEvent::new(user.clone()), UserEvent::ON_POST_SAVE)
}

/// `status()`: lets a user sign in, or not.
fn change_status(request: &RequestHandle, user: &User) -> Page {
    deny_access_unless_granted("user:status", &Value::Null)?;
    validate_csrf(request, TOKEN)?;
    let new_status = parameter(request, "status");
    let new_status = new_status.unwrap_or_else(|| status::USER_DISABLED.into());
    user.set_status(&new_status).map_err(throwable)?;
    add_flash(request, "success", "user.updated_successfully")?;
    let services = services()?;
    let store = || -> Outcome<()> {
        services.manager().persist(user.object())?;
        run_now(services.manager().flush())
    };
    store().map_err(throwable)?;
    redirect_to_route("bolt_users", PhpArray::new())
}

/// `delete()`: the records and files of the user stay, without an author.
fn delete(request: &RequestHandle, user: &User) -> Page {
    deny_access_unless_granted("user:delete", &Value::Null)?;
    validate_csrf(request, TOKEN)?;
    let services = services()?;
    let remove = || -> Outcome<()> {
        let manager = services.manager();
        run_now(manager.remove(user.object()))?;
        for content in repository::content::by_author(manager, user)? {
            content.write("author", Value::Null)?;
            manager.persist(content.object())?;
        }
        for media in repository::media::by_author(manager, user)? {
            media.write("author", Value::Null)?;
            manager.persist(media.object())?;
        }
        run_now(manager.flush())
    };
    remove().map_err(throwable)?;
    add_flash(request, "success", "user.updated_profile")?;
    redirect_to_route("bolt_users", PhpArray::new())
}
