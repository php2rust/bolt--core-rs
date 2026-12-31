//! Port of `src/Controller/Backend/Async/UploadController.php`: the files that
//! a user sends, or that the site reads from an address.

use std::sync::Arc;

use php2rs_compatibility_tools::value::path::basename_str;
use php2rs_compatibility_tools::value::{PhpArray, Thrown, Value, php_array};
use symfony_finder::SplFileInfo;
use symfony_http_client::no_private_network_http_client::NoPrivateNetworkHttpClient;
use symfony_http_client::{HttpClient, HttpClientInterface};
use symfony_http_foundation::request_stack::RequestHandle;
use symfony_http_foundation::uploaded_file::UploadedFile;
use symfony_http_kernel::controller_resolver::Class;
use symfony_http_kernel::exception::Throwable;
use symfony_validator::constraints::url::{Url, UrlOptions};
use symfony_validator::validation;
use symfony_validator::validator::{Constraints, ValidatorInterface};

use crate::controller::backend::files::location as location_of;
use crate::controller::backend::media::store as store_media;
use crate::controller::backend::{deny_access_unless_granted, services};
use crate::controller::{
    ASYNC_ZONE, Page, action, class as class_of, foundation, json, json_error, parameter,
    refused_token, throwable, validate_csrf,
};
use crate::entity::Outcome;
use crate::files::upload::{Handler, Refusal, largest, single};
use crate::files::{clean, media, relative};
use crate::services::Services;
use crate::support::arr;
use crate::{address, site};

pub(super) fn class() -> Class {
    let upload = action("handleUpload", Vec::new(), |arguments| {
        upload(&arguments.request()?)
    });
    let upload_url = action("handleURLUpload", Vec::new(), |arguments| {
        upload_url(&arguments.request()?)
    });
    let name = "Bolt\\Controller\\Backend\\Async\\UploadController";
    class_of(name, Some(ASYNC_ZONE), vec![upload, upload_url])
}

fn check(request: &RequestHandle) -> Result<Option<Page>, Throwable> {
    deny_access_unless_granted("upload", &Value::Null)?;
    Ok(validate_csrf(request, "upload")
        .is_err()
        .then(refused_token))
}

/// `handleUpload()`.
fn upload(request: &RequestHandle) -> Page {
    if let Some(refusal) = check(request)? {
        return refusal;
    }
    let files = request.with(|request| request.files().all().clone());
    keep(request, single(&files))
}

/// `$request->query->getString()`.
pub(super) fn string(
    request: &RequestHandle,
    name: &str,
    default: &str,
) -> Result<String, Throwable> {
    let text = request.with(|request| request.query().get_string(name, default));
    Ok(text.map_err(foundation)?.to_string_lossy().into_owned())
}

/// The folder in a location that the query names, `None` when it is outside of
/// the location.
pub(super) fn target(base: &str, path: &str) -> Outcome<Option<String>> {
    let target = clean(&format!("{base}/{path}"))?;
    let is_outside = relative(&target, base)?.split('/').next() == Some("..");
    Ok((!is_outside).then_some(target))
}

/// Puts the file in the files of the site and in the media library.
fn keep(request: &RequestHandle, file: Result<&UploadedFile, Refusal>) -> Page {
    let name = string(request, "location", "")?;
    deny_access_unless_granted(&format!("managefiles:{name}"), &Value::Null)?;
    let location = location_of(&name)?;
    let path = string(request, "path", "")?;
    let Some(target) = target(&location.folder, &path).map_err(throwable)? else {
        return json_error("You are not allowed to do that.", 400);
    };
    let site = site::current().map_err(throwable)?;
    let config = site.config();
    let handler = Handler {
        folder: &target,
        accepted: &media::accepted_types(config),
        config,
    };
    let filename = match file.and_then(|file| handler.store(file)) {
        Ok(filename) => filename,
        Err(refusal @ Refusal::Rules(_)) => return json_error(&refusal.to_string(), 400),
        Err(Refusal::Failure(message)) => {
            let largest = largest(config);
            let message = format!(
                "{message} Ensure the upload does <em><u>not</u></em> exceed the maximum \
                 filesize of <b>{largest}</b>, and that the destination folder (on the \
                 webserver) is writable."
            );
            return json_error(&message, 400);
        }
    };
    let full = format!("{target}/{filename}");
    let file = SplFileInfo::new(full.as_str(), path.as_str(), filename.as_str());
    let services = services()?;
    let stored = media::of_file(&services, config, &location, &file).and_then(|media| {
        if media::is_image(&media).map_err(throwable)? {
            store_media(&services, &media).map_err(throwable)?;
        }
        media.filename_path().map_err(throwable)
    });
    if stored.is_err() {
        // The site does not need the file without its entry.
        let _ = std::fs::remove_file(&full);
    }
    json(stored?, 200)
}

/// `handleURLUpload()`.
fn upload_url(request: &RequestHandle) -> Page {
    if let Some(refusal) = check(request)? {
        return refusal;
    }
    let url = parameter(request, "url").map_or_else(String::new, |url| arr::text(&url));
    let services = services()?;
    let read = check_url(&url)
        .and_then(|()| address::assert_safe(&url))
        .and_then(|()| read(&services, &url));
    let path = match read {
        Ok(path) => path,
        Err(error) => return json_error(&error.message.to_string_lossy(), 400),
    };
    let name = basename_str(&url);
    let file = UploadedFile::new(path.as_os_str().as_encoded_bytes(), name, None, None, false);
    let file = file.map_err(foundation);
    let answer = file.and_then(|file| keep(request, Ok(&file)));
    // It is a copy for this request only.
    let _ = std::fs::remove_file(path);
    answer
}

/// The first text of the constraint `Url`, as an exception.
fn check_url(url: &str) -> Outcome<()> {
    let constraint = Url::new(UrlOptions {
        // Symfony 6.4 also takes a host such as `localhost`.
        require_tld: Some(false),
        ..UrlOptions::default()
    });
    let validator = validation::create_validator_builder().get_validator();
    let violations = validator
        .validate(
            &url.into(),
            Some(Constraints::One(Arc::new(constraint))),
            None,
        )
        .map_err(|error| error.to_thrown())?;
    violations.iter().next().map_or(Ok(()), |violation| {
        let message = violation.get_message().to_php_string();
        Err(Thrown::new("RuntimeException", message, 0))
    })
}

/// `downloadUrlToFile()`: the file at the address in a file of this server.
fn read(services: &Services, url: &str) -> Outcome<std::path::PathBuf> {
    let failed = |error: std::io::Error| Thrown::new("RuntimeException", error.to_string(), 0);
    let folder = services.cache_folder().join("tmpupload");
    std::fs::create_dir_all(&folder).map_err(failed)?;
    let contents = contents(url)?;
    let path = folder.join(address::random_name()?);
    std::fs::write(&path, contents).map_err(failed)?;
    Ok(path)
}

/// The client follows redirects, so it checks each address that it connects
/// to. It stops at a file that is too large for the site.
fn contents(url: &str) -> Outcome<Vec<u8>> {
    let site = site::current()?;
    let largest = usize::try_from(site.config().max_upload()).unwrap_or(usize::MAX);
    let read = || {
        let client = HttpClient::create(PhpArray::new(), 6, 50)?;
        let client = NoPrivateNetworkHttpClient::new(client, None, &[]);
        let response = client.request("GET", url.as_bytes(), php_array![])?;
        let mut contents = Vec::new();
        for part in client.stream(vec![response.clone()], None) {
            let (_, chunk) = part?;
            contents.extend_from_slice(chunk.get_content()?.as_bytes());
            if contents.len() > largest {
                response.cancel();
                break;
            }
        }
        Ok(contents)
    };
    read().map_err(|error: symfony_http_client::Exception| error.to_thrown())
}
