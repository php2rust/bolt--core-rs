//! Port of `bolt/project`: the program of one site. Make a copy of this folder
//! to start a new site.
//!
//! `bolt-site [ADDRESS]` starts the web server, in the folder of the site or
//! in that of the variable `BOLT_PROJECT_FOLDER`. `bolt-site COMMAND` runs a
//! command as `bin/console` does, and `bolt-site list` shows all commands.

use std::error::Error;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::{env, io};

use bolt::configuration::{SiteOptions, environment};
use bolt::extension::{Code, news, notices, weather};
use bolt::kernel::{Application, Settings};
use bolt::rich_text::RichText;
use bolt::{console, server};
use tokio::runtime::Runtime;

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
        table_prefix: "bolt_".to_owned(),
        backend_url: "/bolt".to_owned(),
        remember_lifetime: 2_592_000,
        extensions: vec![
            #[cfg(feature = "reference-extension")]
            reference_extension::extension(),
            RichText::Article.extension(),
            notices::extension(),
            news::extension(),
            RichText::Redactor.extension(),
            weather::extension(),
        ],
        code: Code::default(),
    })
}

fn main() -> Result<ExitCode, Box<dyn Error>> {
    let project = env::var_os("BOLT_PROJECT_FOLDER").map(PathBuf::from);
    let project = project.unwrap_or_else(|| Path::new(".").to_owned());
    let application = Application::new(settings(project.canonicalize()?)?)?;
    let argument = env::args().nth(1);
    let address = argument.as_deref().unwrap_or(ADDRESS);
    let Ok(address) = address.parse::<SocketAddr>() else {
        let code = console::run(&application)?;
        return Ok(ExitCode::from(u8::try_from(code).unwrap_or(u8::MAX)));
    };
    Runtime::new()?.block_on(server::serve(application, address))?;
    Err(io::Error::other("The server stopped").into())
}
