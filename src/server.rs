//! The web server of a site: the files of the public folder, and the pages.
//! It does what `public/.htaccess` of `bolt/project` tells Apache.

use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;

use axum::Router;
use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use symfony_http_foundation::request::Request as PageRequest;
use symfony_http_foundation::sapi::Ini;
use symfony_http_kernel::exception::Throwable;
use symfony_runtime::error_handler::SymfonyErrorHandler;
use symfony_runtime::http_kernel_runner::RunnableKernel;
use symfony_runtime::server::{FrontController, ServerConfig};
use tokio::net::TcpListener;
use tower_http::services::ServeDir;

use crate::kernel::{self, Application};

/// The files of a theme that a visitor may read.
const PUBLIC_EXTENSIONS: [&str; 30] = [
    "htm", "html", "css", "js", "jpg", "jpeg", "png", "gif", "svg", "pdf", "avif", "webp", "mp3",
    "mp4", "m4a", "m4v", "mpa", "mp", "woff", "woff2", "txt", "ico", "zip", "tgz", "otf", "ttf",
    "eot", "ma", "m4av", "mp4a",
];

/// Whether the request is for a file that is not public, such as a template of
/// a theme.
fn is_private(path: &str) -> bool {
    let file = path.rsplit('/').next().unwrap_or_default();
    let extension = file.rsplit_once('.').map(|(_, extension)| extension);
    let in_theme = path.contains("theme/")
        && extension.is_some_and(|extension| !PUBLIC_EXTENSIONS.contains(&extension));
    in_theme || path.split('/').any(|part| part.starts_with(".ht"))
}

/// Stops the requests for private files, and lets a page answer a request for
/// a PHP file.
async fn guard(
    State(front): State<Arc<FrontController>>,
    request: Request,
    next: Next,
) -> Response {
    let path = request.uri().path();
    if is_private(path) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let is_php = Path::new(path)
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("php"));
    if is_php {
        return front.handle(request).await;
    }
    next.run(request).await
}

/// The program of the server.
pub fn router(application: Application, address: SocketAddr) -> Router {
    let public_folder = application.public_folder();
    // Without settings each page is an error, so the size does not matter.
    let largest_file = application.max_upload().unwrap_or_default();
    let largest_form = largest_file.saturating_mul(2);
    let ini = Ini {
        upload_max_filesize: largest_file,
        post_max_size: largest_form,
        ..Ini::default()
    };
    let config = ServerConfig {
        server_addr: address,
        document_root: public_folder.to_string_lossy().into_owned().into(),
        server_software: "bolt".into(),
        client_max_body_size: usize::try_from(largest_form).unwrap_or(usize::MAX),
        ..ServerConfig::default()
    };
    let make_kernel = move || -> Result<Arc<dyn RunnableKernel>, Throwable> {
        let kernel = application.kernel();
        kernel
            .map(|kernel| kernel as Arc<dyn RunnableKernel>)
            .map_err(|error| Arc::new(error) as Throwable)
    };
    let front = FrontController::new(config, ini, Arc::new(make_kernel))
        .with_bootstrap(Arc::new(|| {
            SymfonyErrorHandler::register(false);
            // `framework.http_method_override`.
            PageRequest::enable_http_method_parameter_override();
        }))
        .with_shutdown(Arc::new(kernel::shut_down));
    let front = Arc::new(front);
    let files = ServeDir::new(public_folder)
        .append_index_html_on_directories(false)
        .call_fallback_on_method_not_allowed(true)
        .fallback(Arc::clone(&front).router());
    Router::new()
        .fallback_service(files)
        .layer(middleware::from_fn_with_state(front, guard))
}

/// Answers requests at the address until the program stops.
pub async fn serve(application: Application, address: SocketAddr) -> std::io::Result<()> {
    let listener = TcpListener::bind(address).await?;
    let router = router(application, listener.local_addr()?);
    let service = router.into_make_service_with_connect_info::<SocketAddr>();
    axum::serve(listener, service).await
}
