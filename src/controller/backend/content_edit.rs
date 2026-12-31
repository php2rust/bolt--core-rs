//! Port of `ContentEditController.php` and `ContentLocalizationController.php`
//! in `src/Controller/Backend`: the editor of records.

use std::sync::Arc;

use php2rs_compatibility_tools::php_array;
use php2rs_compatibility_tools::value::{PhpArray, Value, ops};
use php2rs_doctrine_orm::run_now::run_now;
use symfony_http_foundation::json_response::JsonResponse;
use symfony_http_foundation::request::Request;
use symfony_http_foundation::request_stack::RequestHandle;
use symfony_http_kernel::controller::{Parameter, ResponseHandle};
use symfony_http_kernel::controller_resolver::Class;
use symfony_http_kernel::exception::Throwable;
use symfony_validator::constraint_violation_list::{ConstraintViolationList, ListObject};

use crate::controller::backend::{deny_access_unless_granted, page, services};
use crate::controller::{
    Arguments, BACKEND_ZONE, Page, action, add_flash, class as class_of, clean_parameter,
    foundation, not_found, redirect_to_route, throwable, validate_csrf,
};
use crate::doctrine::listeners::fill_content;
use crate::editing::Editor;
use crate::entity::{Content, Entity, Outcome, User, dates};
use crate::events::ContentEvent;
use crate::repository::content as contents;
use crate::routing::Target;
use crate::security::voters::content;
use crate::services::Services;
use crate::support::arr;
use crate::{presentation, site, validation};

const EDITOR: &str = "@bolt/content/edit.html.twig";

pub(super) fn classes() -> [Class; 2] {
    let id = || vec![Parameter::new("id")];
    let name = vec![Parameter::new("contentType")];
    let methods = vec![
        action("new", name, |arguments| {
            new(&arguments.request()?, &arguments.text(1))
        }),
        action("edit", id(), |arguments| {
            edit(&arguments.request()?, &record(arguments)?)
        }),
        action("save", id(), |arguments| {
            let request = arguments.request()?;
            // PHP makes a record without a content type here, and fails.
            save(&request, &record(arguments)?, IsNew::No)
        }),
        action("duplicate", id(), |arguments| {
            duplicate(&arguments.request()?, &record(arguments)?)
        }),
        action("duplicateSave", id(), |arguments| {
            let original = record(arguments)?;
            deny_access_unless_granted(content::CREATE, &original.value())?;
            let kind = original.read("contentType").map_err(throwable)?;
            new(&arguments.request()?, &arr::text(&kind))
        }),
        action("status", id(), |arguments| {
            change_status(&arguments.request()?, &record(arguments)?)
        }),
        action("delete", id(), |arguments| {
            delete(&arguments.request()?, &record(arguments)?)
        }),
    ];
    let locales = action("locales", id(), |arguments| locales(&record(arguments)?));
    [
        class_of(
            "Bolt\\Controller\\Backend\\ContentEditController",
            Some(BACKEND_ZONE),
            methods,
        ),
        class_of(
            "Bolt\\Controller\\Backend\\ContentLocalizationController",
            Some(BACKEND_ZONE),
            vec![locales],
        ),
    ]
}

/// The record that `id` in the path names: `EntityValueResolver`.
pub(in crate::controller) fn record(arguments: &Arguments<'_>) -> Result<Content, Throwable> {
    let id = ops::to_int(arguments.value(1));
    let services = services()?;
    let found = contents::by_id(services.manager(), id).map_err(throwable)?;
    found.ok_or_else(|| {
        not_found(
            "\"Bolt\\Entity\\Content\" object not found by \
             \"Symfony\\Bridge\\Doctrine\\ArgumentResolver\\EntityValueResolver\".",
        )
    })
}

/// Calls the listeners for an event of a record.
pub(in crate::controller) fn dispatch(
    services: &Services,
    record: &Content,
    name: &str,
) -> Result<(), Throwable> {
    services.dispatch(&mut ContentEvent::new(record.clone()), name)
}

/// The fields of a posted form.
pub(in crate::controller) fn form_data(request: &RequestHandle) -> PhpArray {
    request.with(|request| request.request().all().clone())
}

/// Whether the record of a form is in the database.
#[derive(Clone, Copy, PartialEq, Eq)]
enum IsNew {
    Yes,
    No,
}

/// `new()`.
fn new(request: &RequestHandle, content_type: &str) -> Page {
    let services = services()?;
    let make = || -> Outcome<Content> {
        let record = Content::new()?;
        record.write(
            "author",
            services.user().map_or(Value::Null, |user| user.value()),
        )?;
        record.write("contentType", content_type)?;
        Ok(record)
    };
    let record = make().map_err(throwable)?;
    deny_access_unless_granted(content::CREATE, &record.value())?;
    let fill = || {
        let site = site::current()?;
        fill_content(&record, &site)
    };
    fill().map_err(throwable)?;
    let is_post = request.with_mut(|request| request.is_method("POST"));
    if is_post.map_err(foundation)? {
        return save(request, &record, IsNew::Yes);
    }
    edit(request, &record)
}

/// `edit()`.
fn edit(request: &RequestHandle, record: &Content) -> Page {
    deny_access_unless_granted(content::EDIT, &record.value())?;
    dispatch(&*services()?, record, ContentEvent::ON_EDIT)?;
    let parameters = editor_parameters(request, record).map_err(throwable)?;
    page(EDITOR, parameters)
}

/// The parameters of `renderEditor()`.
fn editor_parameters(request: &RequestHandle, record: &Content) -> Outcome<PhpArray> {
    let site = site::current()?;
    Ok(php_array![
        "record" => record.value(),
        "locales" => record.locales()?,
        "defaultlocale" => site.default_locale(),
        "currentlocale" => edit_locale(request, record)?,
    ])
}

/// `getEditLocale()`: the language of the texts in the editor.
fn edit_locale(request: &RequestHandle, record: &Content) -> Outcome<String> {
    if let Some(locale) = clean_parameter(request, "edit_locale")?
        && record.content_type_locales()?.contains(&locale)
    {
        return Ok(locale);
    }
    let locale = record.default_locale()?;
    Ok(if locale.is_empty() {
        site::current()?.default_locale().to_owned()
    } else {
        locale
    })
}

/// `duplicate()`: the editor with a copy that is not stored.
fn duplicate(request: &RequestHandle, record: &Content) -> Page {
    deny_access_unless_granted(content::CREATE, &record.value())?;
    let services = services()?;
    let copy = || -> Outcome<()> {
        // The menu and the lists still have to find the record itself.
        let manager = services.manager();
        for field in record.raw_fields()? {
            manager.detach(field.object())?;
        }
        manager.detach(record.object())?;
        record.write("id", 0)?;
        record.write(
            "author",
            services.user().map_or(Value::Null, |user| user.value()),
        )?;
        for name in ["createdAt", "modifiedAt", "depublishedAt", "publishedAt"] {
            record.set_date(name, &Value::Null)?;
        }
        Ok(())
    };
    copy().map_err(throwable)?;
    dispatch(&services, record, ContentEvent::ON_DUPLICATE)?;
    let parameters = editor_parameters(request, record).map_err(throwable)?;
    page(EDITOR, parameters)
}

/// `ContentLocalizationController::locales()`.
fn locales(record: &Content) -> Page {
    deny_access_unless_granted(content::VIEW, &record.value())?;
    page(
        "@bolt/content/view_locales.html.twig",
        php_array!["record" => record.value()],
    )
}

/// What the permissions of a change depend on.
#[derive(PartialEq, Eq)]
struct Publication {
    status: String,
    published: Option<i64>,
    depublished: Option<i64>,
}

impl Publication {
    fn of(record: &Content) -> Outcome<Self> {
        Ok(Self {
            status: record.status()?,
            published: dates::timestamp(&record.date("publishedAt")?),
            depublished: dates::timestamp(&record.date("depublishedAt")?),
        })
    }

    /// Whether the status changes, or a date that there was.
    fn changes_to(&self, new: &Self) -> bool {
        let differs = |old: Option<i64>, new| old.is_some() && old != new;
        self.status != new.status
            || differs(self.published, new.published)
            || differs(self.depublished, new.depublished)
    }
}

/// `save()`. The author is not in the form, so its change needs no check.
fn save(request: &RequestHandle, record: &Content, is_new: IsNew) -> Page {
    validate_csrf(request, "editrecord")?;
    let services = services()?;
    if is_new == IsNew::Yes {
        for name in ["publishedAt", "depublishedAt"] {
            record.set_date(name, &Value::Null).map_err(throwable)?;
        }
    }
    deny_access_unless_granted(content::EDIT, &record.value())?;
    let author = record.author().map_err(throwable)?;
    let old = Publication::of(record).map_err(throwable)?;
    let apply = || {
        let site = site::current()?;
        let editor = Editor {
            manager: services.manager(),
            site: &site,
        };
        editor.apply(record, &form_data(request))
    };
    apply().map_err(throwable)?;
    deny_access_unless_granted(content::EDIT, &record.value())?;
    if old.changes_to(&Publication::of(record).map_err(throwable)?) {
        deny_access_unless_granted(content::CHANGE_STATUS, &record.value())?;
    }
    let errors = violations(&services, record).map_err(throwable)?;
    if !errors.is_empty() {
        return refuse(request, &services, record, errors);
    }
    dispatch(&services, record, ContentEvent::PRE_SAVE)?;
    store(&services, record).map_err(throwable)?;
    let parameters = php_array![
        "id" => record.read("id").map_err(throwable)?,
        "edit_locale" => edit_locale(request, record).map_err(throwable)?,
    ];
    dispatch(&services, record, ContentEvent::POST_SAVE)?;
    if request.with(Request::is_xml_http_request) {
        let url = services
            .urls()
            .generate("bolt_content_edit", parameters, Target::Path)
            .map_err(|error| Arc::new(error) as Throwable)?;
        let mut answer = saved_answer(&services, record, author.as_ref()).map_err(throwable)?;
        answer.insert("url", url.into());
        return json(answer, 200);
    }
    add_flash(request, "success", "content.updated_successfully")?;
    redirect_to_route("bolt_content_edit", parameters)
}

/// What the constraints of the content type have against the record. Bolt does
/// not check them unless the site asks for it.
fn violations(services: &Services, record: &Content) -> Outcome<ConstraintViolationList> {
    if site::current()?
        .config()
        .is_on("general/validator_options/enable")
    {
        validation::validate(record, Some(services.shared_translator()))
    } else {
        Ok(ConstraintViolationList::default())
    }
}

/// Shows the editor again, with the errors.
fn refuse(
    request: &RequestHandle,
    services: &Services,
    record: &Content,
    errors: ConstraintViolationList,
) -> Page {
    if request.with(Request::is_xml_http_request) {
        let answer = refused_answer(services, &errors).map_err(throwable)?;
        return json(answer, 422);
    }
    add_flash(request, "danger", "content.validation_errors")?;
    let mut parameters = editor_parameters(request, record).map_err(throwable)?;
    parameters.insert("errors", ListObject::value(errors));
    page(EDITOR, parameters)
}

/// `renderValidationErrors()`.
fn refused_answer(services: &Services, errors: &ConstraintViolationList) -> Outcome<PhpArray> {
    let text = |id: &str| {
        services
            .translator()
            .trans(
                Some(id.as_bytes()),
                &PhpArray::new(),
                None,
                Some(&services.locale()),
            )
            .map(Value::from)
    };
    let errors = errors.iter().map(|error| {
        let line = php_array![
            "property" => error.get_property_path(),
            "message" => error.get_message().to_value(),
        ];
        Value::from(line)
    });
    Ok(php_array![
        "status" => "danger",
        "type" => text("warning")?,
        "notification" => text("flash_messages.notification")?,
        "errors" => PhpArray::list(errors),
    ])
}

/// Stores the record, and then its text for lists, which needs its id.
fn store(services: &Services, record: &Content) -> Outcome<()> {
    let manager = services.manager();
    manager.persist(record.object())?;
    run_now(manager.flush())?;
    record.set_list_format()?;
    manager.persist(record.object())?;
    run_now(manager.flush())
}

/// The answer for the script that saved the record.
fn saved_answer(services: &Services, record: &Content, author: Option<&User>) -> Outcome<PhpArray> {
    let locale = match author {
        Some(author) => author.locale()?,
        None => Some(services.locale()),
    };
    let text = |id: &str| {
        let id = Some(id.as_bytes());
        services
            .translator()
            .trans(id, &PhpArray::new(), None, locale.as_deref())
            .map(Value::from)
    };
    let modified = presentation::formatted(record, "{modifiedAt}", None)?;
    let label = arr::text(&text("field.modifiedAt")?);
    let extras = presentation::extras(record)?;
    Ok(php_array![
        "url" => Value::Null,
        "status" => "success",
        "type" => text("success")?,
        "message" => text("content.updated_successfully")?,
        "notification" => text("flash_messages.notification")?,
        "title" => extras.get_bytes(b"title").cloned().unwrap_or_default(),
        "modified" => format!("({label}: {modified})"),
    ])
}

/// `new JsonResponse()`.
fn json(data: PhpArray, status: i64) -> Page {
    let response = JsonResponse::new(data.into(), status, [("", ""); 0], false);
    let response = response.map_err(|error| Arc::new(error) as Throwable)?;
    Ok(ResponseHandle::new(response.into()))
}

/// The list of the content type of a record.
fn overview(record: &Content) -> Page {
    let slug = record.content_type_slug().map_err(throwable)?;
    redirect_to_route("bolt_content_overview", php_array!["contentType" => slug])
}

/// `status()`.
fn change_status(request: &RequestHandle, record: &Content) -> Page {
    validate_csrf(request, "status")?;
    deny_access_unless_granted(content::CHANGE_STATUS, &record.value())?;
    let services = services()?;
    let status = clean_parameter(request, "status").map_err(throwable)?;
    record
        .set_status(&status.unwrap_or_default())
        .map_err(throwable)?;
    dispatch(&services, record, ContentEvent::PRE_STATUS_CHANGE)?;
    let manager = services.manager();
    manager.persist(record.object()).map_err(throwable)?;
    run_now(manager.flush()).map_err(throwable)?;
    add_flash(request, "success", "content.status_changed_successfully")?;
    dispatch(&services, record, ContentEvent::POST_STATUS_CHANGE)?;
    overview(record)
}

/// `delete()`.
fn delete(request: &RequestHandle, record: &Content) -> Page {
    validate_csrf(request, "delete")?;
    deny_access_unless_granted(content::DELETE, &record.value())?;
    let services = services()?;
    dispatch(&services, record, ContentEvent::PRE_DELETE)?;
    let manager = services.manager();
    run_now(manager.remove(record.object())).map_err(throwable)?;
    run_now(manager.flush()).map_err(throwable)?;
    add_flash(request, "success", "content.deleted_successfully")?;
    dispatch(&services, record, ContentEvent::POST_DELETE)?;
    overview(record)
}
