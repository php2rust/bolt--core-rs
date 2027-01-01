//! The Twig environment of Bolt as the template compiler sees it, for the
//! build scripts of the port and of each site that has a theme of its own.
//!
//! The Twig port compiles templates to Rust when the program is built. The
//! compiler reads only the declarations of functions, filters and tags; what
//! they do is in `bolt::twig`.

pub mod callables;
mod dump;
mod loops;
mod setcontent;
mod translations;

use std::any::Any;
use std::collections::BTreeMap;
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
#[expect(
    clippy::disallowed_types,
    reason = "the environment takes its extensions and tags as Rc"
)]
use std::rc::Rc;
use std::sync::Arc;

use jasny_twig_extensions::{ArrayExtension, PcreExtension, TextExtension};
pub use loops::{BREAK, CONTINUE, levels};
pub use setcontent::NODE as SETCONTENT;
use symfony_asset::Packages;
use symfony_http_foundation::request_stack::RequestStack;
use symfony_http_foundation::url_helper::UrlHelper;
use symfony_routing::request_context::RequestContext;
use symfony_routing::route_collection::RouteCollection;
use symfony_routing::url_generator::UrlGenerator;
use symfony_security_http::logout::LogoutUrlGenerator;
use symfony_twig_bridge::extension::{
    AssetExtension, CsrfExtension, ExpressionExtension, FormExtension, HttpFoundationExtension,
    HttpKernelExtension, LogoutUrlExtension, RoutingExtension, SecurityExtension,
    SerializerExtension, TranslationExtension, WebLinkExtension, YamlExtension,
};
pub use translations::core_translations;
use twig::compiler::{self, Compiler};
use twig::environment::Autoescape;
use twig::expression_parser::ExpressionParser;
use twig::extension::Extension;
use twig::extension::string_loader::StringLoaderExtension;
use twig::token_parser::TokenParser;
use twig::{Environment, EnvironmentOptions, Node, TwigCallable};
use twig_html_extra::HtmlExtension;
use twig_intl_extra::IntlExtension;
use twig_string_extra::StringExtension;

/// The name of the extension that has the functions, filters and tags of
/// Bolt, also at run time.
pub const EXTENSION: &str = "Bolt\\Twig";

/// The extensions with the functions, filters and tags of `src/Twig`. It has
/// no state, so the environment at run time uses it too.
#[derive(Clone, Copy, Debug)]
pub struct Declarations;

impl Extension for Declarations {
    fn name(&self) -> &'static str {
        EXTENSION
    }

    fn functions(&self) -> Vec<TwigCallable> {
        callables::functions()
    }

    fn filters(&self) -> Vec<TwigCallable> {
        callables::filters()
    }

    fn tests(&self) -> Vec<TwigCallable> {
        callables::tests()
    }

    fn expression_parsers(&self) -> Vec<ExpressionParser> {
        callables::operators()
    }

    #[expect(clippy::disallowed_types, reason = "see the import")]
    fn token_parsers(&self) -> Vec<Rc<dyn TokenParser>> {
        vec![
            Rc::new(setcontent::SetcontentTokenParser),
            Rc::new(dump::DumpTokenParser),
            Rc::new(loops::ForeachTokenParser),
            Rc::new(loops::BreakTokenParser),
            Rc::new(loops::ContinueTokenParser),
        ]
    }

    fn compile_statement(
        &self,
        compiler: &mut Compiler<'_>,
        node: &Node,
    ) -> Result<(), twig::Error> {
        match node.attr_bytes("class").as_deref() {
            Some(class) if class == loops::BREAK.as_bytes() => {
                loops::compile(compiler, node, loops::BREAK)
            }
            Some(class) if class == loops::CONTINUE.as_bytes() => {
                loops::compile(compiler, node, loops::CONTINUE)
            }
            _ => setcontent::compile(compiler, node),
        }
    }

    fn as_any(&self) -> Option<&dyn Any> {
        Some(self)
    }
}

/// How the pages of Bolt are escaped, at build time and at run time.
pub fn options() -> EnvironmentOptions {
    EnvironmentOptions {
        autoescape: Autoescape::Name,
        ..EnvironmentOptions::default()
    }
}

/// The environment that compiles the templates.
#[expect(clippy::disallowed_types, reason = "see the import")]
fn environment(own: &[Rc<dyn Extension>]) -> Result<Environment, twig::Error> {
    let urls = UrlGenerator::new(
        RouteCollection::default(),
        RequestContext::default(),
        None,
        None,
    );
    let mut extensions: Vec<Rc<dyn Extension>> = vec![
        Rc::new(AssetExtension::new(Arc::new(Packages::new(None, [])))),
        Rc::new(CsrfExtension),
        Rc::new(FormExtension::new(None)),
        Rc::new(HtmlExtension::new(None)),
        Rc::new(HttpFoundationExtension::new(UrlHelper::new(
            RequestStack::default(),
            None,
        ))),
        Rc::new(HttpKernelExtension),
        Rc::new(IntlExtension::new()),
        Rc::new(RoutingExtension::new(Box::new(urls))),
        Rc::new(SecurityExtension::default()),
        Rc::new(StringExtension::new()),
        Rc::new(StringLoaderExtension),
        Rc::new(TranslationExtension::new(None)),
        Rc::new(WebLinkExtension::new(RequestStack::default())),
        Rc::new(ExpressionExtension),
        Rc::new(LogoutUrlExtension::new(Arc::new(LogoutUrlGenerator::new(
            None, None, None,
        )))),
        Rc::new(SerializerExtension),
        Rc::new(YamlExtension),
        Rc::new(ArrayExtension),
        Rc::new(PcreExtension),
        Rc::new(TextExtension),
        // The last one, because its `asset`, `date`, `length` and `title`
        // replace those of Twig and of Symfony.
        Rc::new(Declarations),
    ];
    extensions.extend(own.iter().cloned());
    Environment::with_options(extensions, options())
}

/// A folder with templates and the start of their names, such as `@bolt/`.
#[derive(Clone, Copy, Debug)]
pub struct Folder<'a> {
    /// The path of the folder.
    pub path: &'a Path,
    /// The namespaces of its templates; an empty text is the main one.
    pub prefixes: &'a [&'a str],
    /// The templates to leave out, such as those for an extension that the
    /// site does not have. PHP finds their errors only when it uses them.
    pub skipped: &'a [&'a str],
}

/// Compiles the templates of the folders to the Rust code of a list named
/// `TEMPLATES`, and of a list named `FUNCTIONS` with the functions that Twig
/// code in the content can call. When two folders have a template with the same name, that of
/// the first folder counts.
///
/// # Errors
///
/// A folder cannot be read, or a template has an error.
pub fn compile(folders: &[Folder<'_>]) -> Result<String, Box<dyn Error>> {
    compile_with(folders, &[])
}

/// The same for templates that use the functions, filters or tags of other
/// Twig extensions, which are not in Bolt.
///
/// # Errors
///
/// As for [`compile`].
#[expect(clippy::disallowed_types, reason = "see the import")]
pub fn compile_with(
    folders: &[Folder<'_>],
    extensions: &[Rc<dyn Extension>],
) -> Result<String, Box<dyn Error>> {
    let mut templates = BTreeMap::new();
    for folder in folders {
        for path in files(folder.path)? {
            let relative = path.strip_prefix(folder.path)?.to_string_lossy();
            let relative = relative.replace('\\', "/");
            if folder.skipped.contains(&relative.as_str()) {
                continue;
            }
            let source = fs::read(&path)?;
            for prefix in folder.prefixes {
                templates
                    .entry(format!("{prefix}{relative}").into_bytes())
                    .or_insert_with(|| source.clone());
            }
        }
    }
    let templates: Vec<(Vec<u8>, Vec<u8>)> = templates.into_iter().collect();
    let environment = environment(extensions)?;
    let compiled = compiler::compile_set(&environment, &templates);
    let compiled =
        compiled.map_err(|error| String::from_utf8_lossy(error.message()).into_owned())?;
    Ok(compiled + &compiler::compile_functions(&environment))
}

/// The files that a theme can use as a template: Twig files and drawings.
fn files(folder: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    let mut folders = vec![folder.to_owned()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder)? {
            let entry = entry?;
            let path = entry.path();
            if entry.file_type()?.is_dir() {
                if entry.file_name() != "node_modules" {
                    folders.push(path);
                }
            } else if path
                .extension()
                .is_some_and(|extension| extension == "twig" || extension == "svg")
            {
                found.push(path);
            }
        }
    }
    Ok(found)
}
