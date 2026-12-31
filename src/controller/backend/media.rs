//! Port of `src/Controller/Backend/MediaEditController.php`: the title and
//! other texts of a file in the media library.

use php2rs_compatibility_tools::value::path::basename_str;
use php2rs_compatibility_tools::value::{PhpArray, Thrown, Value, ops, php_array};
use php2rs_doctrine_orm::run_now::run_now;
use symfony_finder::SplFileInfo;
use symfony_http_foundation::request_stack::RequestHandle;
use symfony_http_kernel::controller::Parameter;
use symfony_http_kernel::controller_resolver::Class;
use symfony_http_kernel::exception::Throwable;

use crate::controller::backend::files::location;
use crate::controller::backend::{deny_access_unless_granted, page, services};
use crate::controller::{
    BACKEND_ZONE, Page, action, add_flash, class as class_of, clean_parameter, redirect_to_route,
    throwable, validate_csrf,
};
use crate::entity::{Entity, Media, Outcome};
use crate::files::media;
use crate::services::Services;
use crate::support::arr;
use crate::{repository, site};

pub(super) fn class() -> Class {
    let id = || vec![Parameter::new("id")];
    let methods = vec![
        action("edit", id(), |arguments| edit(arguments.value(1))),
        action("save", id(), |arguments| {
            save(&arguments.request()?, arguments.value(1))
        }),
        action("new", Vec::new(), |arguments| add(&arguments.request()?)),
    ];
    let name = "Bolt\\Controller\\Backend\\MediaEditController";
    class_of(name, Some(BACKEND_ZONE), methods)
}

fn check() -> Result<(), Throwable> {
    deny_access_unless_granted("media_edit", &Value::Null)
}

/// The file that `id` in the path names, `None` when there is none.
fn found(services: &Services, id: &Value) -> Result<Option<Media>, Throwable> {
    repository::media::by_id(services.manager(), ops::to_int(id)).map_err(throwable)
}

/// `edit()`.
fn edit(id: &Value) -> Page {
    let media = found(&*services()?, id)?;
    check()?;
    let media = media.map(|media| media.value());
    page(
        "@bolt/media/edit.html.twig",
        php_array!["media" => media.unwrap_or_default()],
    )
}

/// `save()`.
fn save(request: &RequestHandle, id: &Value) -> Page {
    let services = services()?;
    let media = found(&services, id)?;
    check()?;
    validate_csrf(request, "media_edit")?;
    let media = media.ok_or_else(|| {
        let message = "Call to a member function setTitle() on null";
        throwable(Thrown::new("Error", message, 0))
    })?;
    let form = request.with(|request| request.request().all().clone());
    change(&media, &form).map_err(throwable)?;
    store(&services, &media).map_err(throwable)?;
    add_flash(request, "success", "content.updated_successfully")?;
    show(&media)
}

fn change(media: &Media, form: &PhpArray) -> Outcome<()> {
    let value = |name| arr::isset(form, name).cloned().unwrap_or_default();
    for name in ["title", "description", "copyright", "originalFilename"] {
        media.write(name, value(name))?;
    }
    for name in ["cropX", "cropY"] {
        media.write(name, ops::to_int(&value(name)))?;
    }
    media.write("cropZoom", ops::to_float(&value("cropZoom")))
}

pub(super) fn store(services: &Services, media: &Media) -> Outcome<()> {
    services.manager().persist(media.object())?;
    run_now(services.manager().flush())
}

/// The page of a file.
fn show(media: &Media) -> Page {
    let id = media.read("id").map_err(throwable)?;
    redirect_to_route("bolt_media_edit", php_array!["id" => id])
}

/// `new()`: adds a file of the site to the library.
fn add(request: &RequestHandle) -> Page {
    check()?;
    let text = |name| clean_parameter(request, name).map_err(throwable);
    let location = location(&text("location")?.unwrap_or_else(|| "files".to_owned()))?;
    let file = format!("/{}", text("file")?.unwrap_or_default());
    let filename = format!("{}{file}", location.folder);
    let file = SplFileInfo::new(filename, "", basename_str(&file));
    let services = services()?;
    let site = site::current().map_err(throwable)?;
    let media = media::of_file(&services, site.config(), &location, &file)?;
    store(&services, &media).map_err(throwable)?;
    show(&media)
}
