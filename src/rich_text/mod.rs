//! Port of the extensions `bolt/article` and `bolt/redactor`, which each new
//! site has: the settings and the widget of their fields.
//!
//! The scripts and styles of the two editors are commercial products of
//! Imperavi. They are not a part of this project. A site that has a licence
//! puts them in `public/assets/article` and `public/assets/redactor`. Without
//! them, such a field is a plain box with HTML.

use std::sync::Arc;

use php2rs_compatibility_tools::php_array;
use php2rs_compatibility_tools::value::json::{
    self, JSON_HEX_APOS, JSON_HEX_QUOT, JSON_PRETTY_PRINT,
};
use php2rs_compatibility_tools::value::{PhpArray, Thrown, Value};
use symfony_cache_contracts::CacheInterface;
use symfony_filesystem::{Filesystem, MirrorOptions, Path};
use symfony_http_foundation::request::Request;
use symfony_http_foundation::request_stack::RequestHandle;
use twig::Environment;
use twig::runtime::Context;

use crate::cache::remembered;
use crate::configuration::parser;
use crate::entity::{Content, Outcome};
use crate::extension::{Extension, Package};
use crate::files::failed;
use crate::kernel::Application;
use crate::repository::content;
use crate::routing::Target as AddressOf;
use crate::services::Services;
use crate::site;
use crate::storage::{ContentQuery, Found, Scope};
use crate::support::arr;
use crate::widget::{Target, Widget, Zone, render};

/// The largest number of records that the editor offers for a link.
const MOST_LINKS: i64 = 100;
const DEPTH: usize = 512;
/// The routes with an editor.
const ROUTES: [&str; 3] = [
    "bolt_content_edit",
    "bolt_content_new",
    "bolt_content_duplicate",
];

/// One of the two editors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RichText {
    /// `bolt/article`.
    Article,
    /// `bolt/redactor`.
    Redactor,
}

impl RichText {
    /// The name of the type of field.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Article => "article",
            Self::Redactor => "redactor",
        }
    }

    /// The editor of a type of field.
    pub fn of_name(name: &str) -> Option<Self> {
        [Self::Article, Self::Redactor]
            .into_iter()
            .find(|editor| editor.name() == name)
    }

    /// The script that makes an editor of a box.
    const fn script(self) -> &'static str {
        match self {
            Self::Article => "assets/article/article-editor.min.js",
            Self::Redactor => "assets/redactor/redactor.min.js",
        }
    }

    /// `config/config.yaml` of the extension, and the settings in its code.
    const fn files(self) -> (&'static str, &'static str) {
        match self {
            Self::Article => (
                include_str!("article_config.yaml"),
                include_str!("article.yaml"),
            ),
            Self::Redactor => (
                include_str!("redactor_config.yaml"),
                include_str!("redactor.yaml"),
            ),
        }
    }

    /// The extension, for the list `extensions` of a site.
    pub fn extension(self) -> Extension {
        let (class, field, version) = match self {
            Self::Article => ("Bolt\\Article\\Extension", "Article", "3.0.1"),
            Self::Redactor => ("Bolt\\Redactor\\Extension", "Redactor", "3.0.0"),
        };
        let name = format!("Bolt Extension to add the {field} FieldType");
        Extension {
            package: Some(Package {
                name: format!("bolt/{}", self.name()),
                description: format!("📝 {name}"),
                authors: vec!["Bob den Otter".to_owned()],
                version: version.to_owned(),
                source: format!("https://github.com/bolt/{}.git", self.name()),
                dependencies: Vec::new(),
            }),
            class: class.to_owned(),
            name,
            default_config: Some(self.files().0),
            widget: Some(match self {
                Self::Article => || Arc::new(Injector(Self::Article)),
                Self::Redactor => || Arc::new(Injector(Self::Redactor)),
            }),
            install: Some(match self {
                Self::Article => |site| Self::Article.install(site),
                Self::Redactor => |site| Self::Redactor.install(site),
            }),
            ..Extension::default()
        }
    }

    /// `install()`: copies the files of the editor from `vendor`, when the
    /// site has the package.
    fn install(self, site: &Application) -> Outcome<()> {
        let source = format!("vendor/bolt/{}/assets", self.name());
        let source = site.project_folder().join(source);
        if !source.is_dir() {
            return Ok(());
        }
        let target = site.public_folder().join("assets");
        let (source, target) = (source.to_string_lossy(), target.to_string_lossy());
        let options = MirrorOptions::default();
        Filesystem
            .mirror(source.as_bytes(), target.as_bytes(), None, options)
            .map_err(|error| failed(&error))
    }

    /// Whether the site has the files of the editor.
    pub fn is_installed(self) -> Outcome<bool> {
        let services = site::current()?.services()?;
        Ok(services.public_folder().join(self.script()).is_file())
    }

    /// `getExtension()->getConfig()`, and the settings in the code.
    fn parsed(self) -> Outcome<(PhpArray, PhpArray)> {
        let (own, code) = self.files();
        let thrown = |error: crate::error::ConfigurationError| {
            Thrown::new("RuntimeException", error.to_string(), 0)
        };
        let site = site::current()?;
        let name = format!("bolt-{}", self.name());
        let config = site.config().extension(&name).map_err(thrown)?;
        let config = match config {
            Some(config) => config,
            None => parser::defaults(own).map_err(thrown)?,
        };
        Ok((config, parser::defaults(code).map_err(thrown)?))
    }

    /// `getConfig()`: the settings for the script.
    pub fn settings(self) -> Outcome<PhpArray> {
        let (config, code) = self.parsed()?;
        let services = site::current()?.services()?;
        let settings = replaced(&arr::part(&code, "defaults"), &self.addresses(&services)?);
        let settings = replaced(&settings, &arr::part(&config, "default"));
        let links = links(&services)?;
        let links = match self {
            Self::Article => php_array!["definedlinks" => php_array!["items" => links]],
            Self::Redactor => php_array!["definedlinks" => links],
        };
        Ok(replaced(&settings, &links))
    }

    /// The addresses of `getDefaults()`.
    fn addresses(self, services: &Services) -> Outcome<PhpArray> {
        let token = services
            .csrf()
            .get_token(&format!("bolt_{}", self.name()))
            .map_err(|error| Thrown::new("RuntimeException", error.to_string(), 0))?;
        let token = token.get_value().to_owned();
        let address = |name: &str, parameters| {
            let url = services.urls().generate(name, parameters, AddressOf::Path);
            url.map(Value::from)
                .map_err(|error| crate::routing::thrown(&error))
        };
        let list = |name| {
            // The last entry shows where the token ends.
            address(
                name,
                php_array!["_csrf_token" => token.as_str(), "foo" => "1"],
            )
        };
        let files = || php_array!["location" => "files"];
        let data = php_array!["_csrf_token" => token.as_str()];
        let is_granted = |permission| services.is_granted(permission, &Value::Null);
        let can_upload = is_granted("upload")?;
        let can_list = is_granted("list_files:files")?;
        Ok(match self {
            Self::Article => {
                let mut settings = php_array![
                    "image" => php_array![
                        "upload" => address("bolt_article_image_upload", files())?,
                        "select" => list("bolt_article_images")?,
                        "data" => data.clone(),
                    ],
                    "filelink" => php_array![
                        "upload" => address("bolt_article_file_upload", files())?,
                        "select" => list("bolt_article_files")?,
                        "data" => data,
                    ],
                ];
                if !can_upload {
                    settings.insert("imageUpload", Value::Null);
                }
                if !can_list {
                    settings.insert("imageManagerJson", Value::Null);
                }
                settings
            }
            Self::Redactor => {
                let upload = php_array![
                    "location" => "files",
                    "_csrf_token" => token.as_str(),
                ];
                let or_null = |is_on: bool, url| if is_on { url } else { Value::Null };
                php_array![
                    "imageUpload" =>
                        or_null(can_upload, address("bolt_redactor_upload", files())?),
                    "imageManagerJson" => or_null(can_list, list("bolt_redactor_images")?),
                    "fileUpload" => address("bolt_redactor_upload", upload)?,
                    "fileManagerJson" => list("bolt_redactor_files")?,
                    "imageData" => data,
                ]
            }
        })
    }

    /// The settings as the text for a script.
    pub fn settings_text(self) -> Outcome<String> {
        let flags = JSON_HEX_QUOT | JSON_HEX_APOS;
        let flags = match self {
            Self::Article => flags,
            Self::Redactor => flags | JSON_PRETTY_PRINT,
        };
        let settings = self.settings()?.into();
        let text = json::encode(&settings, flags, DEPTH).ok();
        let text = text.and_then(|encoded| encoded.json);
        let text =
            text.ok_or_else(|| Thrown::new("InvalidArgumentException", "json_encode error", 0))?;
        Ok(text)
    }

    /// `articleIncludes()` and `redactorIncludes()`: the files of the plugins.
    pub fn includes(self) -> Outcome<String> {
        let (config, code) = self.parsed()?;
        let plugins = replaced(&arr::part(&code, "plugins"), &arr::part(&config, "plugins"));
        let settings = arr::part(&config, "default");
        let mut html = String::new();
        for name in arr::part(&settings, "plugins").values() {
            for file in arr::part(&plugins, &arr::text(name)).values() {
                let base = format!("/assets/{}/plugins/", self.name());
                html.push_str(&include(&format!("{base}{}", arr::text(file))));
            }
        }
        if self == Self::Redactor {
            for file in arr::part(&settings, "includes").values() {
                html.push_str(&include(&public_path(&arr::text(file))?));
            }
        }
        Ok(html)
    }
}

/// `array_replace_recursive()`.
fn replaced(first: &PhpArray, second: &PhpArray) -> PhpArray {
    let mut result = first.clone();
    for (key, value) in second {
        let value = match (result.get(key), value) {
            (Some(Value::Array(held)), Value::Array(new)) => replaced(held, new).into(),
            _ => value.clone(),
        };
        result.insert(key.clone(), value);
    }
    result
}

/// The tag for a script or a style.
fn include(path: &str) -> String {
    match path.rsplit_once('.').map(|(_, extension)| extension) {
        Some("css") => format!("<link rel=\"stylesheet\" href=\"{path}\">\n"),
        Some("js") => format!("<script src=\"{path}\"></script>\n"),
        _ => "\n".to_owned(),
    }
}

/// `makePath()`: the address of a file with a path from the configuration.
fn public_path(file: &str) -> Outcome<String> {
    let site = site::current()?;
    let failed =
        |error: &dyn std::error::Error| Thrown::new("RuntimeException", error.to_string(), 0);
    let path = site
        .config()
        .paths()
        .resolve_relative(file)
        .map_err(|error| failed(&error))?;
    let services = site.services()?;
    let public = services.public_folder().to_string_lossy();
    let relative =
        Path::make_relative(path.as_bytes(), public.as_bytes()).map_err(|error| failed(&error))?;
    Ok(format!("/{}", String::from_utf8_lossy(&relative)))
}

/// `getLinks()`: the latest records, for the button of a link. The list stays
/// in the cache for 30 minutes, as in PHP, but not after a change of a record.
fn links(services: &Services) -> Outcome<PhpArray> {
    const KEY: &str = "editor_insert_links";
    const LIFETIME: i64 = 1800;
    let types = linked_types()?;
    let state = content::state(services.manager())?;
    let locale = site::current()?.locale().unwrap_or_default().to_owned();
    let state = format!("{locale} {types} {state}");
    let make = || {
        let links = latest_links(services, &types)?;
        Ok(php_array!["state" => state.as_str(), "links" => links].into())
    };
    let pool = services.cache()?;
    let mut held = arr::cast(&remembered(&pool, KEY, LIFETIME, make)?);
    if arr::text_of(&held, "state") != state {
        pool.delete(KEY.as_bytes())
            .map_err(|error| Thrown::new("RuntimeException", error.to_string(), 0))?;
        held = arr::cast(&remembered(&pool, KEY, LIFETIME, make)?);
    }
    Ok(arr::part(&held, "links"))
}

/// The names of the content types whose records have a page.
fn linked_types() -> Outcome<String> {
    let types: Vec<String> = site::current()?
        .section("contenttypes")
        .iter()
        .filter(|(_, definition)| {
            let definition = arr::cast(definition);
            matches!(definition.get_bytes(b"viewless"), Some(Value::Bool(false)))
        })
        .map(|(name, _)| arr::key_text(name))
        .collect();
    Ok(types.join(","))
}

/// `getLinksHelper()`.
fn latest_links(services: &Services, types: &str) -> Outcome<PhpArray> {
    let parameters = php_array![
        "status" => "published",
        "returnmultiple" => true,
        "order" => "-modifiedAt",
    ];
    let query = ContentQuery::new(services.manager(), types, &parameters, Scope::Frontend)?;
    let records = match query.fetch_page(1, MOST_LINKS)? {
        Found::Many(pager) => pager.entities::<Content>(),
        Found::One(_) => Vec::new(),
    };
    let first = php_array!["name" => "(Choose an existing Record)", "url" => ""];
    let mut links = PhpArray::new();
    links.insert("___", first.into());
    for record in records {
        let extras = crate::presentation::extras(&record)?;
        let text = |name| arr::text_of(&extras, name);
        let id = arr::text(&crate::entity::Entity::read(&record, "id")?);
        let title = text("title");
        let link = php_array![
            "name" => format!("{title} [{} № {id}]", text("name")),
            "url" => extras.get_bytes(b"link").cloned().unwrap_or_default(),
        ];
        links.insert(title, link.into());
    }
    let mut sorted: Vec<_> = links
        .iter()
        .map(|(key, link)| (key.bytes().to_ascii_lowercase(), link.clone()))
        .collect();
    sorted.sort_by(|(first, _), (second, _)| first.cmp(second));
    Ok(PhpArray::list(sorted.into_iter().map(|(_, link)| link)))
}

/// `ArticleInjectorWidget` and `RedactorInjectorWidget`: the scripts of an
/// editor, on the pages with a form for a record.
#[derive(Clone, Copy, Debug)]
pub struct Injector(pub RichText);

fn shows_editor(request: &RequestHandle) -> bool {
    let route = crate::controller::parameter(request, "_route");
    let is_get = request.with_mut(|request: &mut Request| request.is_method("GET"));
    route.is_some_and(|route| ROUTES.contains(&arr::text(&route).as_str())) && is_get == Ok(true)
}

impl Widget for Injector {
    fn name(&self) -> &'static str {
        match self.0 {
            RichText::Article => "Article Injector Widget",
            RichText::Redactor => "Redactor Injector Widget",
        }
    }

    fn targets(&self) -> Vec<Target> {
        vec![Target::AfterJs]
    }

    fn zone(&self) -> Zone {
        Zone::Backend
    }

    fn priority(&self) -> i64 {
        200
    }

    fn render(&self, twig: &Environment, _parameters: &PhpArray) -> Outcome<Option<String>> {
        let services = site::current()?.services()?;
        if !self.0.is_installed()? || !shows_editor(&services.request()) {
            return Ok(None);
        }
        let template = format!("@{}/injector.html.twig", self.0.name());
        let html = render(twig, &template, Context::new())?;
        Ok(html.map(|html| crate::widget::boxed(self.name(), &html)))
    }
}
