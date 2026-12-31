//! Port of `FilemanagerController.php` and `FileEditController.php` in
//! `src/Controller/Backend`: the folders with files, and the editor for the
//! text of a file.

use std::fs;

use php2rs_compatibility_tools::value::path::{basename_extension, basename_str, dirname_str};
use php2rs_compatibility_tools::value::{PhpArray, PhpString, Thrown, Value, php_array};
use php2rs_doctrine_orm::run_now::run_now;
use symfony_filesystem::php::is_writable;
use symfony_filesystem::{Filesystem, Path};
use symfony_finder::object::FinderObject;
use symfony_finder::{Error as FinderError, Finder};
use symfony_http_foundation::redirect_response::RedirectResponse;
use symfony_http_foundation::request::Request;
use symfony_http_foundation::request_stack::RequestHandle;
use symfony_http_kernel::controller::{Parameter, ResponseHandle};
use symfony_http_kernel::controller_resolver::Class;
use symfony_http_kernel::exception::{HttpArgs, HttpException, Throwable};
use symfony_yaml::Flags;

use crate::controller::backend::{deny_access_unless_granted, page, services};
use crate::controller::{
    BACKEND_ZONE, Page, action, add_flash, class as class_of, clean_parameter, foundation,
    page_number, parameter, redirect_to_route, refused_token, throwable, url, validate_csrf,
};
use crate::entity::{Entity, Outcome};
use crate::files::{self, FileLocation, canonicalize, clean, failed};
use crate::repository::{self, Pager};
use crate::services::Services;
use crate::site;
use crate::support::arr;

/// The number of files on a page.
const PER_PAGE: i64 = 60;

pub(super) fn classes() -> [Class; 2] {
    let class = |name: &str, methods| {
        let name = format!("Bolt\\Controller\\Backend\\{name}Controller");
        class_of(&name, Some(BACKEND_ZONE), methods)
    };
    let location = || vec![Parameter::new("location")];
    let folders = vec![
        action("filemanager", location(), |arguments| {
            folder(&arguments.request()?, &arguments.text(1))
        }),
        action("delete", Vec::new(), |arguments| {
            delete_folder(&arguments.request()?)
        }),
        action("create", Vec::new(), |arguments| {
            create_folder(&arguments.request()?)
        }),
    ];
    let files = vec![
        action("edit", location(), |arguments| {
            edit(&arguments.request()?, &arguments.text(1))
        }),
        action("save", Vec::new(), |arguments| save(&arguments.request()?)),
        action("handleDelete", Vec::new(), |arguments| {
            delete(&arguments.request()?)
        }),
        action("handleDuplicate", Vec::new(), |arguments| {
            duplicate(&arguments.request()?)
        }),
    ];
    [class("Filemanager", folders), class("FileEdit", files)]
}

/// `getFromRequest()`.
fn text(request: &RequestHandle, name: &str) -> Result<Option<String>, Throwable> {
    clean_parameter(request, name).map_err(throwable)
}

/// `getFromRequest()` for a parameter that must be there.
fn needed(request: &RequestHandle, name: &str) -> Result<String, Throwable> {
    text(request, name)?.ok_or_else(|| {
        let message = format!("Argument \"{name}\" must be of type string, null given");
        throwable(Thrown::new("TypeError", message, 0))
    })
}

/// `denyAccessUnlessGranted()` for the files of a location.
pub(super) fn deny_unless_manager(location: &str) -> Result<(), Throwable> {
    deny_access_unless_granted(&format!("managefiles:{location}"), &Value::Null)
}

/// `FileLocations::get()` for a location that must be there.
pub(super) fn location(key: &str) -> Result<FileLocation, Throwable> {
    let found = site::current().and_then(|site| FileLocation::of(site.config(), key));
    found.map_err(throwable)?.ok_or_else(|| {
        let message = "Call to a member function getBasepath() on null";
        throwable(Thrown::new("Error", message, 0))
    })
}

/// `filemanager()`.
fn folder(request: &RequestHandle, key: &str) -> Page {
    deny_unless_manager(key)?;
    let mut path = text(request, "path")?.unwrap_or_default();
    if !path.ends_with('/') {
        path.push('/');
    }
    if !path.starts_with('/') {
        path.insert(0, '/');
    }
    let view = view(request)?;
    let location = location(key)?;
    let services = services()?;
    let number = page_number(request).map_err(throwable)?;
    let mut parameters = content(&services, &location, &path, number).map_err(throwable)?;
    parameters.insert("path", path.into());
    parameters.insert("view", view.into());
    page("@bolt/finder/finder.html.twig", parameters)
}

/// The kind of list: `list` or `cards`. PHP stores the choice in the session,
/// but it does not read it from there.
fn view(request: &RequestHandle) -> Result<&'static str, Throwable> {
    let Some(view) = text(request, "view")? else {
        let view = text(request, "filemanager_view")?;
        let is_list = view.is_none_or(|view| view == "list");
        return Ok(if is_list { "list" } else { "cards" });
    };
    let view = if view == "cards" { "cards" } else { "list" };
    let session = request.with_mut(Request::get_session).map_err(foundation)?;
    session
        .set("filemanager_view", view.into())
        .map_err(foundation)?;
    Ok(view)
}

fn content(
    services: &Services,
    location: &FileLocation,
    path: &str,
    number: i64,
) -> Outcome<PhpArray> {
    let folder = canonicalize(&location.folder, path)?;
    let find = |select: fn(&mut Finder) -> &mut Finder| -> Result<Finder, FinderError> {
        let mut finder = Finder::new();
        select(finder.r#in(&folder)?.depth("== 0")?).sort_by_name(false);
        Ok(finder)
    };
    let found = find(Finder::files).and_then(|finder| {
        let files = finder.get_iterator()?;
        files.collect::<Result<Vec<_>, _>>()
    });
    let files = found.map_err(|error| error.to_thrown())?;
    let files = PhpArray::list(files.into_iter().map(Value::new_object));
    let folders = find(Finder::directories).map_err(|error| error.to_thrown())?;
    let parent = if path == "/" {
        String::new()
    } else {
        clean(&format!("{path}/.."))?
    };
    let media = repository::media::everything(services.manager())?;
    let all_files = if location.show_all {
        location.all_files()?.into()
    } else {
        Value::Bool(false)
    };
    Ok(php_array![
        "location" => Value::new_object(location.clone()),
        "finder" => Value::new_object(Pager::of_array(&files, number, PER_PAGE)?),
        "folders" => Value::new_object(FinderObject::from(folders)),
        "parent" => parent,
        "media" => PhpArray::list(media.iter().map(Entity::value)),
        "allfiles" => all_files,
    ])
}

/// The page of a folder.
fn show_folder(location: &str, path: String) -> Page {
    redirect_to_route(
        "bolt_filemanager",
        php_array!["location" => location, "path" => path],
    )
}

/// Refuses the folder of the location itself: Bolt deletes all its files when
/// the request has no path.
fn inside(path: Option<String>) -> Result<String, Throwable> {
    let is_inside = |path: &String| {
        let cleaned = clean(path).unwrap_or_default();
        !matches!(cleaned.trim_start_matches('/'), "" | ".")
    };
    path.filter(is_inside).ok_or_else(|| {
        HttpException::bad_request(HttpArgs::message("Invalid filename")).throwable()
    })
}

fn exists(path: &str) -> Result<bool, Throwable> {
    let exists = Filesystem::new().exists(&[path.as_bytes()]);
    exists.map_err(|error| throwable(failed(&error)))
}

/// `FilemanagerController::delete()`.
fn delete_folder(request: &RequestHandle) -> Page {
    if validate_csrf(request, "filemanager-delete").is_err() {
        return refused_token();
    }
    let path = inside(text(request, "path")?)?;
    let key = text(request, "location")?.unwrap_or_default();
    deny_unless_manager(&key)?;
    let folder = canonicalize(&location(&key)?.folder, &path).map_err(throwable)?;
    let (kind, message) = if !exists(&folder)? {
        ("warning", "filemanager.delete_folder_missing")
    } else if Filesystem::new().remove(&[folder.as_bytes()]).is_ok() {
        ("success", "filemanager.delete_folder_successful")
    } else {
        ("danger", "filemanager.delete_folder_error")
    };
    add_flash(request, kind, message)?;
    show_folder(&key, clean(&format!("{path}/..")).map_err(throwable)?)
}

/// `FilemanagerController::create()`.
fn create_folder(request: &RequestHandle) -> Page {
    if validate_csrf(request, "filemanager-create").is_err() {
        return refused_token();
    }
    let mut path = text(request, "path")?.unwrap_or_default();
    path.push_str(&text(request, "folderName")?.unwrap_or_default());
    let key = text(request, "location")?.unwrap_or_default();
    deny_unless_manager(&key)?;
    let folder = canonicalize(&location(&key)?.folder, &path).map_err(throwable)?;
    if exists(&folder)? {
        add_flash(
            request,
            "warning",
            "filemanager.create_folder_already_exists",
        )?;
        add_flash(request, "danger", "filemanager.create_folder_error")?;
    } else if Filesystem::new().mkdir(folder.as_bytes(), 0o777).is_ok() {
        add_flash(request, "success", "filemanager.create_folder_success")?;
    } else {
        add_flash(request, "danger", "filemanager.create_folder_error")?;
    }
    show_folder(&key, clean(&format!("{path}/..")).map_err(throwable)?)
}

/// The page with the text of a file.
fn editor(location: &str, file: &str, filename: &str, contents: Value) -> Page {
    page(
        "@bolt/finder/editfile.html.twig",
        php_array![
            "location" => location,
            "file" => file,
            "contents" => contents,
            "writable" => is_writable(filename.as_bytes()),
        ],
    )
}

/// `FileEditController::edit()`.
fn edit(request: &RequestHandle, key: &str) -> Page {
    deny_unless_manager(key)?;
    let file = needed(request, "file")?;
    let filename = canonicalize(&location(key)?.folder, &file).map_err(throwable)?;
    let contents =
        fs::read(&filename).map_or(Value::Bool(false), |text| PhpString::from(text).into());
    editor(key, &file, &filename, contents)
}

/// `FileEditController::save()`.
fn save(request: &RequestHandle) -> Page {
    validate_csrf(request, "editfile")?;
    let file = needed(request, "file")?;
    let key = text(request, "location")?.unwrap_or_default();
    deny_unless_manager(&key)?;
    let contents = arr::text(&parameter(request, "editfile").unwrap_or_default());
    let extension = Path::get_extension(file.as_bytes(), false);
    let extension = String::from_utf8_lossy(&extension);
    let folder = location(&key)?.folder;
    let filename = clean(&format!("{folder}/{file}")).map_err(throwable)?;
    let path = files::relative(&filename, &folder).map_err(throwable)?;
    let types = site::current().map_err(throwable)?;
    let types = types.config().get("general/accept_file_types");
    let types = arr::cast(&types.unwrap_or_default());
    let is_accepted = types.values().any(|kind| arr::text(kind) == extension);
    if !is_accepted || path.starts_with("../") {
        add_flash(request, "warning", "You are not allowed to do that.")?;
        return redirect_to_route("bolt_dashboard", PhpArray::new());
    }
    if matches!(extension.as_ref(), "yml" | "yaml")
        && let Err(error) = symfony_yaml::parse(contents.as_bytes(), Flags::PARSE_CUSTOM_TAGS)
    {
        add_flash(request, "error", &error.to_string())?;
        return editor(&key, &file, &filename, contents.into());
    }
    if write(&filename, &contents) {
        add_flash(request, "success", "editfile.updated_successfully")?;
    } else {
        add_flash(request, "warning", "editfile.could_not_write")?;
    }
    let next = php_array!["location" => key, "file" => file];
    let next = url("bolt_file_edit", next)?;
    let next = RedirectResponse::new(next, 302, [("", ""); 0]).map_err(foundation)?;
    Ok(ResponseHandle::new(next.into()))
}

/// `FileWriter::writeFile()`: the new text replaces the file in one step. It
/// makes no folder.
fn write(filename: &str, contents: &str) -> bool {
    std::path::Path::new(&dirname_str(filename)).is_dir()
        && Filesystem::new()
            .dump_file(filename.as_bytes(), contents.as_bytes())
            .is_ok()
}

/// The file of a link in the file manager. Bolt uses the name of the location
/// as a folder of the public files, so it finds only those in `files`.
fn public_file(services: &Services, key: &str, path: &str) -> Result<String, Throwable> {
    let folder = services.public_folder().join(key);
    canonicalize(&folder.to_string_lossy(), path).map_err(throwable)
}

/// `handleDelete()`.
fn delete(request: &RequestHandle) -> Page {
    if validate_csrf(request, "file-delete").is_err() {
        return refused_token();
    }
    let key = text(request, "location")?.unwrap_or_default();
    deny_unless_manager(&key)?;
    let path = inside(text(request, "path")?)?;
    let services = services()?;
    let manager = services.manager();
    let forget = || -> Outcome<()> {
        let Some(media) = repository::media::by_filename(manager, &path, &key)? else {
            return Ok(());
        };
        run_now(manager.remove(media.object()))?;
        run_now(manager.flush())
    };
    forget().map_err(throwable)?;
    let filename = public_file(&services, &key, &path)?;
    let removed = Filesystem::new().remove(&[filename.as_bytes()]);
    removed.map_err(|error| throwable(failed(&error)))?;
    add_flash(request, "success", "file.delete_success")?;
    show_folder(&key, dirname_str(&path))
}

/// `handleDuplicate()`.
fn duplicate(request: &RequestHandle) -> Page {
    if validate_csrf(request, "file-duplicate").is_err() {
        return refused_token();
    }
    let key = text(request, "location")?.unwrap_or_default();
    deny_unless_manager(&key)?;
    let path = text(request, "path")?.unwrap_or_default();
    let original = public_file(&*services()?, &key, &path)?;
    let copy = free_name(&original)?;
    let copied = Filesystem::new().copy(original.as_bytes(), copy.as_bytes(), false);
    copied.map_err(|error| throwable(failed(&error)))?;
    add_flash(request, "success", "file.duplicate_success")?;
    show_folder(&key, dirname_str(&path))
}

/// `getCopyFilepath()`: `photo (1).jpg` for a copy of `photo.jpg`.
fn free_name(path: &str) -> Result<String, Throwable> {
    let name = basename_str(path);
    let extension = String::from_utf8_lossy(basename_extension(name.as_bytes())).into_owned();
    let stem = name
        .strip_suffix(&format!(".{extension}"))
        .filter(|stem| !stem.is_empty())
        .unwrap_or(name);
    let mut copy = path.to_owned();
    let mut number = 1;
    while exists(&copy)? {
        let name = format!("{stem} ({number}).{extension}");
        copy = canonicalize(&dirname_str(path), &name).map_err(throwable)?;
        number += 1;
    }
    Ok(copy)
}
