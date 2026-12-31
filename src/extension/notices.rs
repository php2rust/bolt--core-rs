//! Port of the extension `bolt/configuration-notices-widget`: what the owner
//! of a site should correct in its settings, on the dashboard.
//!
//! The checks of PHP itself, of its extensions and of the cache of Symfony are
//! not here.

use std::collections::BTreeSet;
use std::net::IpAddr;
use std::sync::Arc;

use php2rs_compatibility_tools::php_array;
use php2rs_compatibility_tools::value::url::parse_url;
use php2rs_compatibility_tools::value::{PhpArray, Value, ops};
use symfony_filesystem::Filesystem;
use symfony_http_client::{HttpClient, HttpClientInterface};
use symfony_http_foundation::request::Request;
use twig::Environment;
use twig::runtime::Context;

use crate::configuration::{Config, parser};
use crate::doctrine::dialect::Dialect;
use crate::entity::Outcome;
use crate::entity::field::kind;
use crate::extension::{Extension, Package};
use crate::routing::{Target as AddressOf, thrown};
use crate::services::Services;
use crate::support::arr;
use crate::widget::{Target, Widget, Zone, boxed, render};
use crate::{canonical, site};

const NAME: &str = "Configuration Notices Widget";
/// The names of the numbers in `severity`.
const LEVELS: [&str; 4] = ["", "info", "warning", "danger"];
/// `$defaultDomainPartials`: parts of the host names of sites that are not
/// public.
const LOCAL: [&str; 12] = [
    ".dev",
    "dev.",
    "devel.",
    "development.",
    "test.",
    ".test",
    "new.",
    ".new",
    ".local",
    "local.",
    ".wip",
    "localhost",
];
/// `$generalForbiddenFieldNames`, with the spelling of PHP.
const RESERVED: [&str; 17] = [
    "id",
    "definitionfromcontenttypeconfig",
    "twig",
    "definiiton",
    "icon",
    "author",
    "status",
    "createdat",
    "modifiedat",
    "publishedat",
    "depublishedat",
    "fields",
    "field",
    "statuses",
    "authorname",
    "taxonomies",
    "array",
];
/// `$setForbiddenFieldNames`.
const RESERVED_IN_SET: [&str; 16] = [
    "id",
    "definition",
    "name",
    "apivalue",
    "value",
    "defaultvalue",
    "new",
    "parsedvalue",
    "twigvalue",
    "sortorder",
    "locale",
    "version",
    "parent",
    "label",
    "type",
    "contentselect",
];

/// `Bolt\ConfigurationNoticesWidget\Extension`.
pub fn extension() -> Extension {
    Extension {
        package: Some(Package {
            name: "bolt/configuration-notices-widget".to_owned(),
            description: "💡 A small tool to point out common pitfalls for Bolt 5 configuration \
                          settings"
                .to_owned(),
            authors: ["Bolt developers", "Bob den Otter"]
                .map(str::to_owned)
                .to_vec(),
            version: "3.0.0".to_owned(),
            source: "https://github.com/bolt/configuration-notices-widget.git".to_owned(),
            dependencies: Vec::new(),
        }),
        class: "Bolt\\ConfigurationNoticesWidget\\Extension".to_owned(),
        name: "Bolt Configuration Notices Widget".to_owned(),
        default_config: Some(include_str!("notices_config.yaml")),
        menu: None,
        widget: Some(|| Arc::new(Notices)),
        install: None,
    }
}

/// `sprintf()` with only `%s`.
fn filled(text: &str, values: &[&str]) -> String {
    let mut parts = text.split("%s");
    let mut filled = parts.next().unwrap_or_default().to_owned();
    let mut values = values.iter();
    for part in parts {
        filled.push_str(values.next().unwrap_or(&""));
        filled.push_str(part);
    }
    filled
}

/// `Checks`: looks for problems and collects the notices.
struct Checks<'a> {
    config: &'a Config,
    services: &'a Services,
    settings: PhpArray,
    texts: PhpArray,
    severity: i64,
    notices: Vec<Value>,
}

impl Checks<'_> {
    /// `setNotice()`: the values for the notice and for its explanation.
    fn add(&mut self, name: &str, notice: &[&str], info: &[&str]) {
        let texts = arr::part(&self.texts, name);
        let severity = arr::isset(&texts, "severity").map_or(0, ops::to_int);
        self.severity = self.severity.max(severity);
        let level = usize::try_from(severity).ok();
        let level = level.and_then(|level| LEVELS.get(level)).unwrap_or(&"");
        let entry = php_array![
            "severity" => *level,
            "notice" => filled(&arr::text_of(&texts, "notice"), notice),
            "info" => filled(&arr::text_of(&texts, "info"), info),
        ];
        self.notices.push(entry.into());
    }

    /// `getResults()`.
    fn run(&mut self) -> Outcome<()> {
        let types = self.section("contenttypes");
        for definition in &types {
            self.check_slug(definition);
        }
        for definition in &types {
            self.check_kinds(definition);
        }
        self.check_locales(&types);
        self.check_overlap(&types);
        self.check_address()?;
        self.check_folders()?;
        self.check_canonical()?;
        if self.config.is_on("general/maintenance_mode") {
            self.add("maintenance", &[], &[]);
        }
        for definition in &types {
            let slug = arr::text_of(definition, "slug");
            self.check_names(&arr::part(definition, "fields"), &slug);
        }
        for definition in &types {
            self.check_inferred_slug(definition);
        }
        self.check_theme()
    }

    fn section(&self, name: &str) -> Vec<PhpArray> {
        let section = self.config.get(name);
        let section = section.as_ref().map_or_default(arr::cast);
        section.values().map(arr::cast).collect()
    }

    /// `slugUsesCheck()`: only the first problem of a content type.
    fn check_slug(&mut self, definition: &PhpArray) {
        let own = arr::text_of(definition, "name");
        let fields = arr::part(definition, "fields");
        for (name, field) in fields.iter() {
            let field = arr::cast(field);
            if arr::text_of(&field, "type") != "slug" {
                continue;
            }
            let Some(uses) = field.get(&"uses".into()) else {
                self.add("slug_without_uses", &[&own, &arr::key_text(name)], &[]);
                return;
            };
            let uses = arr::cast(uses);
            let missing = uses.values().map(arr::text);
            let missing = missing
                .into_iter()
                .find(|used| fields.get(&used.as_str().into()).is_none());
            if let Some(missing) = missing {
                self.add("slug_of_nothing", &[&own, &missing], &[]);
                return;
            }
        }
    }

    /// `fieldTypesCheck()`.
    fn check_kinds(&mut self, definition: &PhpArray) {
        let own = arr::text_of(definition, "name");
        let slug = arr::text_of(definition, "slug");
        for field in arr::part(definition, "fields").values() {
            let kind = arr::text_of(&arr::cast(field), "type");
            if !kind::exists(&kind) {
                self.add("field_type", &[&kind, &own], &[&slug, &kind]);
            }
        }
    }

    /// `localizedFieldsAndContentLocalesCheck()`.
    fn check_locales(&mut self, types: &[PhpArray]) {
        let mut without_fields = Vec::new();
        let mut without_locales = Vec::new();
        for definition in types {
            let own = arr::text_of(definition, "name");
            let fields = arr::part(definition, "fields");
            let localized = fields.iter().filter(|(_, field)| {
                let field = arr::cast(field);
                arr::isset(&field, "localize").is_some_and(Value::is_truthy)
            });
            let localized: Vec<String> = localized.map(|(name, _)| arr::key_text(name)).collect();
            match (
                arr::part(definition, "locales").is_empty(),
                localized.is_empty(),
            ) {
                (true, false) => without_locales.push((own, localized.join(" ,"))),
                (false, true) => without_fields.push(own),
                _ => {}
            }
        }
        if !without_fields.is_empty() {
            self.add("locales_without_fields", &[&without_fields.join(", ")], &[]);
        }
        for (own, localized) in without_locales {
            self.add("fields_without_locales", &[&localized, &own], &[&own]);
        }
    }

    /// `duplicateTaxonomyAndContentTypeCheck()`.
    fn check_overlap(&mut self, types: &[PhpArray]) {
        let names = |definitions: &[PhpArray]| {
            let mut names: Vec<String> = Vec::new();
            for property in ["slug", "singular_slug"] {
                names.extend(definitions.iter().map(|d| arr::text_of(d, property)));
            }
            names
        };
        let taxonomies: BTreeSet<String> = names(&self.section("taxonomies")).into_iter().collect();
        let mut overlap = names(types);
        let mut seen = BTreeSet::new();
        overlap.retain(|name| taxonomies.contains(name) && seen.insert(name.clone()));
        if !overlap.is_empty() {
            self.add("overlap", &[&overlap.join("</code>, <code>")], &[]);
        }
    }

    /// `singleHostnameCheck()`, `ipAddressCheck()` and `topLevelCheck()`.
    fn check_address(&mut self) -> Outcome<()> {
        let request = self.services.request();
        let host = request.with_mut(Request::get_http_host);
        let host = host
            .map_err(|error| crate::widget::thrown(&error))?
            .to_string_lossy()
            .into_owned();
        if !host.contains('.') {
            self.add("single_host_name", &[&host], &[]);
        }
        if host.parse::<IpAddr>().is_ok() {
            self.add("ip_address", &[&host], &[]);
        }
        if request
            .with_mut(Request::get_base_url)
            .is_ok_and(|base| !base.is_empty())
        {
            self.add("subfolder", &[], &[]);
        }
        Ok(())
    }

    /// `isWritable()`: writes a file in a folder of the site.
    fn is_writable(&self, folder: &str, name: &str) -> Outcome<bool> {
        let path = format!("{}/{name}", self.config.paths().resolve(folder)?);
        let written = Filesystem.dump_file(path.as_bytes(), b"ok");
        Ok(written
            .and_then(|()| Filesystem.remove(&[path.as_bytes()]))
            .is_ok())
    }

    /// `writableFolderCheck()` and `thumbsFolderCheck()`.
    fn check_folders(&mut self) -> Outcome<()> {
        let name = format!("configtester_{}.txt", std::process::id());
        let mut folders = vec!["files", "config", "cache"];
        if Dialect::of(&***self.services.manager()) == Dialect::Sqlite {
            folders.push("database");
        }
        for folder in folders {
            if !self.is_writable(folder, &name)? {
                let paths = self.config.paths();
                let path = paths.resolve(folder)?;
                let path = path.replace(&paths.resolve("site")?, "…");
                self.add("folder", &[folder], &[&path]);
            }
        }
        if self.config.is_on("general/thumbnails/save_files")
            && !self.is_writable("thumbs", &name)?
        {
            self.add("thumbs", &[], &[]);
        }
        Ok(())
    }

    /// `canonicalCheck()`.
    fn check_canonical(&mut self) -> Outcome<()> {
        let request = self.services.request();
        let own = request
            .with_mut(Request::get_scheme_and_http_host)
            .map_err(|error| crate::widget::thrown(&error))?;
        let site_address = canonical::base(&request)?;
        let start = |address: &[u8]| -> Option<String> {
            let url = parse_url(address)?;
            let (scheme, host) = (url.scheme?, url.host?);
            let scheme = String::from_utf8_lossy(&scheme);
            Some(format!("{scheme}://{}", String::from_utf8_lossy(&host)))
        };
        let (Some(own), Some(canonical)) = (start(own.as_bytes()), start(site_address.as_bytes()))
        else {
            return Ok(());
        };
        if own != canonical {
            let login = format!("{canonical}{}", self.services.backend_url());
            self.add("canonical", &[&canonical], &[&login, &login]);
        }
        Ok(())
    }

    /// `checkInferredSlug()`.
    fn check_inferred_slug(&mut self, definition: &PhpArray) {
        let inferred = arr::part(definition, "inferred_slug");
        let mut names = inferred.values().map(arr::text);
        if let (Some(first), Some(second)) = (names.next(), names.next()) {
            let own = arr::text_of(definition, "name");
            let slug = arr::text_of(definition, "slug");
            self.add("inferred_slug", &[&own, &first, &second], &[&slug]);
        }
    }

    /// `checkFieldName()` for fields and the fields in them.
    fn check_names(&mut self, fields: &PhpArray, content_type: &str) {
        for (name, field) in fields.iter() {
            let (name, field) = (arr::key_text(name), arr::cast(field));
            let lower = name.to_lowercase();
            let inner = arr::part(&field, "fields");
            match arr::text_of(&field, "type").as_str() {
                "set" => {
                    if RESERVED_IN_SET.contains(&lower.as_str()) {
                        self.add("name_in_set", &[content_type, &name], &[&name]);
                    }
                    self.check_names(&inner, content_type);
                }
                "collection" => self.check_names(&inner, content_type),
                _ if RESERVED.contains(&lower.as_str()) => {
                    self.add("name", &[&name, content_type], &[]);
                }
                _ => {}
            }
        }
    }

    /// `onLocalUrl()`: whether the site is one that only its author sees.
    fn is_local(&self) -> bool {
        let request = self.services.request();
        let Ok(host) = request.with_mut(Request::get_host) else {
            return false;
        };
        let host = host.to_string_lossy();
        if host.parse::<IpAddr>().is_ok() {
            return true;
        }
        let own = arr::part(&self.settings, "local_domains");
        let mut own = own.values().map(arr::text);
        own.any(|part| host.contains(&part)) || LOCAL.iter().any(|part| host.contains(part))
    }

    /// `unauthorizedThemeFilesCheck()`: whether visitors can read a template.
    fn check_theme(&mut self) -> Outcome<()> {
        let checks = arr::part(&self.settings, "checks");
        let is_on = arr::isset(&checks, "theme_folder_access").is_some_and(Value::is_truthy);
        if !is_on || self.is_local() {
            return Ok(());
        }
        let name = "configtester_access.twig";
        let path = format!("{}/{name}", self.config.paths().resolve("theme")?);
        if Filesystem.dump_file(path.as_bytes(), b"ok").is_ok() {
            let home = self
                .services
                .urls()
                .generate("homepage", PhpArray::new(), AddressOf::Address)
                .map_err(|error| thrown(&error))?;
            let theme = self.config.text("general/theme");
            if is_readable(&format!("{home}theme/{theme}/{name}")) {
                self.add("theme_files", &[], &[]);
            }
            // The next check writes the file again.
            let _ = Filesystem.remove(&[path.as_bytes()]);
        }
        Ok(())
    }
}

/// `isReachable()`.
fn is_readable(url: &str) -> bool {
    HttpClient::create(PhpArray::new(), 6, 50)
        .and_then(|client| client.request("GET", url.as_bytes(), PhpArray::new()))
        .and_then(|response| response.get_status_code())
        .is_ok_and(|status| status == 200)
}

/// `ConfigurationWidget`.
#[derive(Clone, Copy, Debug)]
struct Notices;

impl Widget for Notices {
    fn name(&self) -> &'static str {
        NAME
    }

    fn targets(&self) -> Vec<Target> {
        vec![Target::Template("dashboard_aside_top")]
    }

    fn zone(&self) -> Zone {
        Zone::Backend
    }

    fn priority(&self) -> i64 {
        100
    }

    fn render(&self, twig: &Environment, _parameters: &PhpArray) -> Outcome<Option<String>> {
        let site = site::current()?;
        let mut checks = Checks {
            config: site.config(),
            services: &*site.services()?,
            settings: extension().config(site.config())?,
            texts: parser::defaults(include_str!("notices.yaml"))?,
            severity: 0,
            notices: Vec::new(),
        };
        checks.run()?;
        if checks.notices.is_empty() {
            return Ok(Some(String::new()));
        }
        let mut context = Context::new();
        let results =
            php_array!["severity" => checks.severity, "notices" => PhpArray::list(checks.notices)];
        context.insert("results", results.into());
        let template = "@configuration-notices-widget/configuration.html.twig";
        let html = render(twig, template, context)?;
        Ok(html.map(|html| boxed(NAME, &html)))
    }
}
