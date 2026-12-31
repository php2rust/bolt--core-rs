//! Port of `bolt/project`: the program of one site. Make a copy of this folder
//! to start a new site.
//!
//! `bolt-site [ADDRESS]` starts the web server, in the folder of the site or
//! in that of the variable `BOLT_PROJECT_FOLDER`.

use std::error::Error;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::{env, io};

use bolt::configuration::{SiteOptions, environment};
use bolt::extension::{news, notices, weather};
use bolt::kernel::{Application, Settings};
use bolt::rich_text::RichText;
use bolt::server;

mod theme;

/// The address when none is given.
const ADDRESS: &str = "127.0.0.1:8000";
/// `app_locales` of `config/services.yaml`.
const LOCALES: &str = "en|nl|es|fr|de|pl|it|hu|pt_BR|ja|nb|nn|nl_NL|nl_BE|is|ru|cs|bg";

/// The parameters of `config/services.yaml`.
fn settings(project: PathBuf) -> Result<Settings, Box<dyn Error>> {
    let environment = environment::load(&project)?;
    Ok(Settings {
        options: SiteOptions {
            environment,
            project,
            public_folder: "public".to_owned(),
            default_locale: "en".to_owned(),
            locales: LOCALES.to_owned(),
        },
        theme: theme::TEMPLATES,
        translations: include_str!(concat!(env!("OUT_DIR"), "/translations.json")),
        table_prefix: "bolt_".to_owned(),
        backend_url: "/bolt".to_owned(),
        remember_lifetime: 2_592_000,
        extensions: vec![
            RichText::Article.extension(),
            notices::extension(),
            news::extension(),
            RichText::Redactor.extension(),
            weather::extension(),
        ],
    })
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let project = env::var_os("BOLT_PROJECT_FOLDER").map(PathBuf::from);
    let project = project.unwrap_or_else(|| Path::new(".").to_owned());
    let project = project.canonicalize()?;
    let address: SocketAddr = env::args()
        .nth(1)
        .unwrap_or_else(|| ADDRESS.to_owned())
        .parse()?;
    let application = Application::new(settings(project)?)?;
    server::serve(application, address).await?;
    Err(io::Error::other("The server stopped").into())
}
