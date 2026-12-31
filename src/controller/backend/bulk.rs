//! Port of `src/Controller/Backend/BulkOperationsController.php`: changes to
//! the records that are selected in a list.

use php2rs_compatibility_tools::value::{PhpArray, Thrown, Value, ops};
use php2rs_doctrine_orm::run_now::run_now;
use symfony_http_foundation::request_stack::RequestHandle;
use symfony_http_kernel::controller::{Parameter, ResponseHandle};
use symfony_http_kernel::controller_resolver::Class;

use crate::controller::backend::content_edit::{dispatch, form_data};
use crate::controller::backend::{deny_access_unless_granted, services};
use crate::controller::{
    BACKEND_ZONE, Page, action, add_flash, class as class_of, throwable, url, validate_csrf,
};
use crate::entity::{Content, Entity, Outcome};
use crate::events::ContentEvent;
use crate::repository::content as contents;
use crate::services::Services;
use crate::support::arr;

pub(super) fn class() -> Class {
    let status = action("status", vec![Parameter::new("status")], |arguments| {
        change_status(&arguments.request()?, &arguments.text(1))
    });
    let delete = action("delete", Vec::new(), |arguments| {
        delete(&arguments.request()?)
    });
    class_of(
        "Bolt\\Controller\\Backend\\BulkOperationsController",
        Some(BACKEND_ZONE),
        vec![status, delete],
    )
}

/// The records of the form. PHP fails when one of them does not exist; here
/// the others are changed.
fn selected(services: &Services, request: &RequestHandle) -> Outcome<Vec<Content>> {
    let ids = arr::text_of(&form_data(request), "records");
    let mut records = Vec::new();
    for id in ids.split(',') {
        let id = ops::to_int(&id.into());
        records.extend(contents::by_id(services.manager(), id)?);
    }
    Ok(records)
}

/// The page that the user came from.
fn back(services: &Services, request: &RequestHandle) -> Page {
    let referer = request.with(|request| request.headers().get("referer", None));
    let page = match referer {
        Some(referer) => referer.as_bytes().to_vec(),
        None => url("bolt_dashboard", PhpArray::new())?.into_bytes(),
    };
    let utils = services
        .http_utils()
        .ok_or_else(|| throwable(Thrown::new("LogicException", "There is no security", 0)))?;
    let redirect = request.with_mut(|request| utils.create_redirect_response(request, &page, 302));
    Ok(ResponseHandle::new(redirect?.into()))
}

fn change_status(request: &RequestHandle, status: &str) -> Page {
    deny_access_unless_granted("bulk_operations", &Value::Null)?;
    validate_csrf(request, "batch")?;
    let services = services()?;
    let change = || -> Outcome<()> {
        for record in selected(&services, request)? {
            record.set_status(status)?;
            services.manager().persist(record.object())?;
        }
        run_now(services.manager().flush())
    };
    change().map_err(throwable)?;
    add_flash(request, "success", "content.status_changed_successfully")?;
    back(&services, request)
}

fn delete(request: &RequestHandle) -> Page {
    deny_access_unless_granted("bulk_operations", &Value::Null)?;
    validate_csrf(request, "batch")?;
    let services = services()?;
    let records = selected(&services, request).map_err(throwable)?;
    for record in &records {
        run_now(services.manager().remove(record.object())).map_err(throwable)?;
    }
    if let Some(record) = records.last() {
        dispatch(&services, record, ContentEvent::POST_DELETE)?;
    }
    run_now(services.manager().flush()).map_err(throwable)?;
    add_flash(request, "success", "content.deleted_successfully")?;
    back(&services, request)
}
