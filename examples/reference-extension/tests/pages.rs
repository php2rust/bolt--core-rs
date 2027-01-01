//! The pages of the extension, compared with those that PHP gives
//! (`tests/data`, from a site with the original extension).

use std::collections::BTreeMap;
use std::path::PathBuf;

use bolt::configuration::SiteOptions;
use bolt::extension::Code;
use bolt::kernel::{Application, Settings};
use php2rs_compatibility_tools::value::PhpArray;
use rstest::{fixture, rstest};
use symfony_http_foundation::request::Request;
use symfony_http_foundation::request_stack::RequestHandle;
use symfony_http_kernel::http_kernel::HttpKernelInterface;

/// A site without a theme and extensions.
pub fn settings() -> Settings {
    let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let environment = [
        ("APP_ENV", "test"),
        ("APP_SECRET", "example"),
        ("DATABASE_URL", "sqlite:///:memory:"),
        ("MAILER_DSN", "null://null"),
    ];
    let environment = environment.map(|(name, value)| (name.to_owned(), value.to_owned()));
    Settings {
        options: SiteOptions {
            environment: BTreeMap::from(environment),
            project: folder.join("../../tests/sites/core"),
            public_folder: "public".to_owned(),
            default_locale: "en".to_owned(),
            locales: "en|nl|ja|nb".to_owned(),
        },
        theme: &[],
        table_prefix: "bolt_".to_owned(),
        backend_url: "/bolt".to_owned(),
        remember_lifetime: 0,
        extensions: Vec::new(),
        code: Code::default(),
    }
}

/// The text of a page and its header `X-Own`.
pub fn get(site: &Application, path: &str) -> (String, Option<String>) {
    let request = Request::create(format!("http://localhost{path}")).unwrap();
    let kernel = site.kernel().unwrap();
    let response = kernel.handle(
        &RequestHandle::new(request),
        <dyn HttpKernelInterface>::MAIN_REQUEST,
        false,
    );
    response.unwrap().with(|response| {
        let content = response.get_content().unwrap();
        let header = response.headers().get("X-Own", None);
        let header = header.map(|value| value.to_string_lossy().into_owned());
        (content.to_string_lossy().into_owned(), header)
    })
}

#[fixture]
fn site() -> Application {
    Application::new(Settings {
        extensions: vec![reference_extension::extension()],
        ..settings()
    })
    .unwrap()
}

#[rstest]
#[case::default_name("/extensions/reference", include_str!("data/default.html"))]
#[case::name("/extensions/reference/bob", include_str!("data/bob.html"))]
#[case::html("/extensions/reference/%3Cb%3E", include_str!("data/html.html"))]
fn the_page_is_the_same_as_in_php(site: Application, #[case] path: &str, #[case] recorded: &str) {
    assert_eq!(get(&site, path).0, recorded);
}

/// A field with `allow_twig` can use the function of the extension.
#[rstest]
fn twig_code_in_the_content_can_call_the_function(site: Application) {
    let request = RequestHandle::new(Request::create("http://localhost/").unwrap());
    let kernel = site.kernel().unwrap();

    let text = kernel.with_templates(&request, |environment| {
        let template = environment.create_template(b"{{ rot13('<b>') }}", None);
        template.unwrap().render(environment, PhpArray::new())
    });

    assert_eq!(text.unwrap().unwrap().unwrap(), b"<o>");
}
