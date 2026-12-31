//! Port of `src/Extension`: the extensions of a site.

use crate::backend_menu::Item;
use crate::entity::Outcome;

/// `ExtensionBackendMenuInterface::addItems()`.
pub type AddToMenu = fn(&mut Item) -> Outcome<()>;

/// `ExtensionInterface`: what templates can know about an extension.
#[derive(Clone, Debug)]
pub struct Extension {
    /// The name of the package, such as `bolt/article`.
    pub package: String,
    /// `getClass()`.
    pub class: String,
    /// `getName()`.
    pub name: String,
    /// Adds items to the menu of the control panel.
    pub menu: Option<AddToMenu>,
}
