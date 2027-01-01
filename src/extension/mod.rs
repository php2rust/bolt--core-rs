//! Port of `src/Extension`: the extensions of a site.

use std::path::Path;
use std::sync::Arc;

use php2rs_compatibility_tools::value::{PhpArray, PhpObject, Value, php_array};
use symfony_filesystem::Filesystem;
use twig::Environment;

use crate::backend_menu::Item;
use crate::configuration::Config;
use crate::entity::Outcome;
use crate::files::failed;
use crate::kernel::Application;
use crate::support::collection::{COLLECTION, Collection};
use crate::support::str::slug;
use crate::widget::{Widget, boxed, render};
use crate::{services, site};

mod code;
mod fetch;
pub mod news;
pub mod notices;
pub mod weather;

pub use code::{AddListeners, Code, DeclareControllers, MakeCommands, MakeFields, MakeTwig};

/// `ExtensionBackendMenuInterface::addItems()`.
pub type AddToMenu = fn(&mut Item) -> Outcome<()>;

/// What `composer.json` says about the package of an extension.
#[derive(Clone, Debug, Default)]
pub struct Package {
    /// The name, such as `bolt/article`.
    pub name: String,
    /// The text that says what the package does.
    pub description: String,
    /// The names of the authors.
    pub authors: Vec<String>,
    /// The version, such as `3.0.1`.
    pub version: String,
    /// The address of the source code.
    pub source: String,
    /// The packages that it needs, with their versions.
    pub dependencies: Vec<(String, String)>,
}

impl Package {
    /// The package as the templates read it.
    fn value(&self) -> Value {
        let authors = self.authors.iter();
        let authors = authors.map(|author| php_array!["name" => author.as_str()].into());
        php_array![
            "name" => self.name.as_str(),
            "prettyName" => self.name.as_str(),
            "description" => self.description.as_str(),
            "authors" => PhpArray::list(authors),
            "version" => self.version.as_str(),
            "prettyVersion" => self.version.as_str(),
            "sourceUrl" => self.source.as_str(),
        ]
        .into()
    }
}

/// `ExtensionInterface`: what a site knows about an extension. Only the class
/// and the name must be there: `..Extension::default()` gives the others.
#[derive(Clone, Debug, Default)]
pub struct Extension {
    /// `getComposerPackage()`.
    pub package: Option<Package>,
    /// `getClass()`.
    pub class: String,
    /// `getName()`.
    pub name: String,
    /// `config/config.yaml` of the package: the settings that a site starts
    /// with.
    pub default_config: Option<&'static str>,
    /// Adds items to the menu of the control panel.
    pub menu: Option<AddToMenu>,
    /// Makes the widget that it adds to the pages.
    pub widget: Option<fn() -> Arc<dyn Widget>>,
    /// `install()`: what `extensions:configure` does for the extension.
    pub install: Option<fn(&Application) -> Outcome<()>>,
    /// `initialize()`: runs for each controller, before it makes its page. It
    /// can add more widgets and listeners, and read the request.
    pub initialize: Option<AddListeners>,
    /// Its routes, controllers, functions for templates and other code.
    pub code: Code,
}

impl Extension {
    /// The name of its files in `config/extensions`: that of its namespace.
    fn config_name(&self) -> String {
        let namespace = self.class.rsplit_once('\\');
        slug(namespace.map_or("", |(namespace, _)| namespace))
    }

    /// `getConfigFilenames()`: the names of its two files.
    fn config_filenames(&self) -> [String; 2] {
        let name = self.config_name();
        [format!("{name}.yaml"), format!("{name}_local.yaml")]
    }

    /// `getConfig()`: the settings in its files. The first call makes the main
    /// file.
    pub fn config(&self, config: &Config) -> Outcome<PhpArray> {
        let [main, _] = self.config_filenames();
        let main = format!("{}/{main}", config.paths().resolve("extensions_config")?);
        if let Some(text) = self.default_config
            && !Path::new(&main).exists()
        {
            Filesystem
                .dump_file(main.as_bytes(), text.as_bytes())
                .map_err(|error| failed(&error))?;
        }
        Ok(config.extension(&self.config_name())?.unwrap_or_default())
    }

    /// `hasConfigFilenames()`: the files that the site has, below its folder
    /// with settings.
    pub fn present_config_filenames(&self, config: &Config) -> Outcome<Vec<String>> {
        let folder = config.paths().resolve("extensions_config")?;
        let parent = Path::new(&folder).file_name().unwrap_or_default();
        let parent = parent.to_string_lossy();
        let names = self.config_filenames().into_iter();
        Ok(names
            .filter(|name| Path::new(&folder).join(name).is_file())
            .map(|name| format!("{parent}/{name}"))
            .collect())
    }

    /// `BaseWidget::run()`: the HTML of a widget of this extension. The
    /// template also gets the variable `extension`.
    pub fn render_widget(
        &self,
        twig: &Environment,
        widget: &str,
        template: &str,
        parameters: &PhpArray,
    ) -> Outcome<Option<String>> {
        let mut context = parameters.clone();
        context.insert("extension", self.value());
        let html = render(twig, template, context)?;
        Ok(html.map(|html| boxed(widget, &html)))
    }

    /// The extension as a value for a template.
    pub fn value(&self) -> Value {
        Value::new_object(self.clone())
    }
}

impl PhpObject for Extension {
    fn class(&self) -> &'static str {
        "Bolt\\Extension\\BaseExtension"
    }

    fn properties(&self) -> PhpArray {
        PhpArray::new()
    }

    fn methods(&self) -> Vec<String> {
        [
            "getClass",
            "getComposerPackage",
            "getConfig",
            "getName",
            "getSlug",
            "hasConfigFilenames",
        ]
        .map(str::to_owned)
        .to_vec()
    }

    fn call_method(&self, name: &str, _arguments: &[Value]) -> Option<Outcome<Value>> {
        let in_site = |read: &dyn Fn(&Config) -> Outcome<Value>| read(site::current()?.config());
        Some(match name.to_ascii_lowercase().as_str() {
            "getclass" => Ok(self.class.as_str().into()),
            "getcomposerpackage" => Ok(self.package.as_ref().map_or(Value::Null, Package::value)),
            "getconfig" => in_site(&|config| {
                let settings = self.config(config)?;
                Ok(Collection::value(COLLECTION, settings))
            }),
            "getname" => Ok(self.name.as_str().into()),
            "getslug" => Ok(slug(&self.name).into()),
            "hasconfigfilenames" => in_site(&|config| {
                let names = self.present_config_filenames(config)?;
                Ok(PhpArray::list(names.into_iter().map(Value::from)).into())
            }),
            _ => return None,
        })
    }
}

/// `ExtensionRegistry::getExtension()`: the extension with this class, or with
/// this text in front of a `\` in its class.
pub fn find<'a>(services: &'a services::Services, name: &str) -> Option<&'a Extension> {
    let mut all = services.extensions().iter();
    let part = format!("{name}\\");
    all.clone()
        .find(|extension| extension.class == name)
        .or_else(|| all.find(|extension| extension.class.contains(&part)))
}
