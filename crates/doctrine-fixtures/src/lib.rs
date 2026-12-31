//! Port of `doctrine/data-fixtures` and of the command of
//! `doctrine/doctrine-fixtures-bundle`: writes test data in a database.
//!
//! An application gives its fixtures with [`Source`], in the order that the
//! container of PHP has them, which is that of their class names.

pub mod command;
mod executor;
mod loader;
mod purger;
mod references;

use std::sync::Arc;

use php2rs_compatibility_tools::value::Thrown;
use php2rs_doctrine_orm::entity_manager_interface::EntityManagerInterface;
pub use references::References;

/// What a function of the port gives.
pub type Result<T> = std::result::Result<T, Thrown>;

/// The entity manager of the application.
pub type Manager = Arc<dyn EntityManagerInterface>;

/// `FixtureInterface`, with the methods of `FixtureGroupInterface` and
/// `DependentFixtureInterface`.
pub trait Fixture {
    /// The full name of the PHP class.
    fn class(&self) -> &str;

    /// `getGroups()`. The name of the class without its namespace is always a
    /// group too.
    fn groups(&self) -> &[&str] {
        &[]
    }

    /// `getDependencies()`: the classes that must run before this one.
    fn dependencies(&self) -> &[&str] {
        &[]
    }

    /// `load()`: writes the data. `references` has the entities of this and of
    /// earlier fixtures.
    fn load(&self, manager: &Manager, references: &References) -> Result<()>;
}

/// What [`Source::run`] calls with the entity manager and the fixtures.
pub type Act<'a> = &'a mut dyn FnMut(&Manager, &[&dyn Fixture]) -> Result<()>;

/// The fixtures of an application.
pub trait Source: Send {
    /// The name of the database, for the question before all its data is
    /// deleted.
    fn database(&self) -> Result<String>;

    /// Makes the fixtures, and calls `act` with them.
    fn run(&self, act: Act<'_>) -> Result<()>;
}

/// An exception of PHP.
fn exception(class: &str, message: impl Into<String>) -> Thrown {
    let message: String = message.into();
    Thrown::new(class, message, 0)
}
