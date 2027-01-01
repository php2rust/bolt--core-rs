//! The own code of a site or of an extension: what PHP finds in `src` with the
//! container, the attributes of the controllers and `config/routes`.

use std::fmt;
#[expect(
    clippy::disallowed_types,
    reason = "the Twig environment takes its extensions as Rc"
)]
use std::rc::Rc;
use std::sync::Arc;

use symfony_console::command::command::Command;
use symfony_event_dispatcher::EventDispatcher;
use symfony_http_kernel::controller_resolver::{ClassRegistry, DeclarationError};
use twig::interpreter::functions::NamedFunction;

use crate::entity::Outcome;
use crate::entity::field::kind::FieldKind;
use crate::kernel::Application;
use crate::services::Services;
use crate::templating::Theme;

/// Adds listeners to the dispatcher of a request.
pub type AddListeners = fn(&EventDispatcher, &Arc<Services>) -> Outcome<()>;

/// Declares controllers.
pub type DeclareControllers = fn(&mut ClassRegistry) -> Result<(), DeclarationError>;
/// Makes a Twig extension.
#[expect(clippy::disallowed_types, reason = "see the import")]
pub type MakeTwig = fn() -> Rc<dyn twig::extension::Extension>;
/// Makes commands for the console.
pub type MakeCommands = fn(&Application) -> symfony_console::exception::Result<Vec<Command>>;
/// Makes types of fields.
pub type MakeFields = fn() -> Vec<Arc<dyn FieldKind>>;

/// What a site or an extension adds to the program. Each part can be absent:
/// `Code { routes, ..Code::default() }`.
#[derive(Clone, Default)]
pub struct Code {
    /// The routes as YAML, with the names of Symfony: `path`, `controller`,
    /// `defaults`, `requirements`, `methods`, `host`, `schemes` and `options`.
    /// These routes come before those of the public pages of Bolt.
    pub routes: &'static str,
    /// The routes that come after all others, such as those of the controllers
    /// in `src/Controller` of a site in PHP.
    pub last_routes: &'static str,
    /// Declares the classes of the controllers that the routes name.
    pub controllers: Option<DeclareControllers>,
    /// Adds the listeners that the container of PHP knows, before a request
    /// starts.
    pub listeners: Option<AddListeners>,
    /// Makes the Twig extension with the own functions, filters and tags. The
    /// build script must give the same one to `bolt_build::compile_with()`.
    pub twig: Option<MakeTwig>,
    /// The compiled templates.
    pub templates: Theme,
    /// The functions of `twig`, for Twig code in the content: the list
    /// `FUNCTIONS` that `bolt_build::compile_with()` writes.
    pub functions: &'static [NamedFunction],
    /// Makes the commands for the console.
    pub commands: Option<MakeCommands>,
    /// The own types of fields.
    pub fields: Option<MakeFields>,
    /// Declares the classes of entities and gives their names.
    pub entities: Option<fn() -> Vec<String>>,
}

impl fmt::Debug for Code {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Code")
            .field("templates", &self.templates.len())
            .finish_non_exhaustive()
    }
}
