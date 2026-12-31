//! Port of `src/Extension`: the extensions of a site.

/// `ExtensionInterface`: what templates can know about an extension.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Extension {
    /// The name of the package, such as `bolt/article`.
    pub package: String,
    /// `getClass()`.
    pub class: String,
    /// `getName()`.
    pub name: String,
}
