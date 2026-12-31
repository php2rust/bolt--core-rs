//! Port of `ReferenceRepository.php`: the entities that fixtures give a name,
//! for the fixtures after them.

use std::cell::RefCell;

use php2rs_compatibility_tools::value::{Object, PhpArray, Value};
use php2rs_doctrine_orm::run_now::run_now;

use crate::{Manager, Result, exception};

struct Reference {
    class: String,
    name: String,
    object: Object,
    /// The identifier, when the database has the entity.
    identity: Option<PhpArray>,
}

pub struct References {
    manager: Manager,
    held: RefCell<Vec<Reference>>,
}

impl References {
    pub(crate) const fn new(manager: Manager) -> Self {
        Self {
            manager,
            held: RefCell::new(Vec::new()),
        }
    }

    /// `setReference()`.
    pub fn set(&self, name: &str, object: &Object) -> Result<()> {
        let class = self.class(object)?;
        let mut held = self.held.borrow_mut();
        let known = held
            .iter_mut()
            .find(|each| each.class == class && each.name == name);
        if let Some(known) = known {
            known.object = Object::clone(object);
            // As in PHP, an entity that is not stored keeps the identifier of
            // the entity that had the name before.
            if let Some(identity) = self.identity(object)? {
                known.identity = Some(identity);
            }
            return Ok(());
        }
        held.push(Reference {
            class,
            name: name.to_owned(),
            object: Object::clone(object),
            identity: self.identity(object)?,
        });
        Ok(())
    }

    /// `addReference()`: each name can be used one time for a class.
    pub fn add(&self, name: &str, object: &Object) -> Result<()> {
        let class = self.class(object)?;
        if self.has(name, &class) {
            let message = format!(
                "Reference to \"{name}\" for class \"{class}\" already exists, use method \
                 setReference() in order to override it"
            );
            return Err(exception("BadMethodCallException", message));
        }
        self.set(name, object)
    }

    /// `hasReference()`.
    pub fn has(&self, name: &str, class: &str) -> bool {
        let held = self.held.borrow();
        held.iter()
            .any(|each| each.class == class && each.name == name)
    }

    /// The names of the references to entities of a class, in the order in
    /// which the fixtures made them.
    pub fn names(&self, class: &str) -> Vec<String> {
        let held = self.held.borrow();
        let of_class = held.iter().filter(|each| each.class == class);
        of_class.map(|each| each.name.clone()).collect()
    }

    /// `getReference()`: the entity, or one that loads itself when the manager
    /// does not have the first one any more.
    pub fn get(&self, name: &str, class: &str) -> Result<Object> {
        let mut held = self.held.borrow_mut();
        let found = held
            .iter_mut()
            .find(|each| each.class == class && each.name == name);
        let Some(reference) = found else {
            let message = format!("Reference to \"{name}\" for class \"{class}\" does not exist");
            return Err(exception("OutOfBoundsException", message));
        };
        if let Some(identity) = &reference.identity
            && !self.manager.contains(&reference.object)?
        {
            let identity = Value::Array(identity.clone());
            if let Some(object) = run_now(self.manager.get_reference(class, identity))? {
                reference.object = object;
            }
        }
        Ok(Object::clone(&reference.object))
    }

    /// `ORMReferenceListener`: keeps the identifiers that the database gave,
    /// before the manager forgets the entities.
    pub(crate) fn remember(&self) -> Result<()> {
        for reference in &mut *self.held.borrow_mut() {
            if let Some(identity) = self.identity(&reference.object)? {
                reference.identity = Some(identity);
            }
        }
        Ok(())
    }

    fn class(&self, object: &Object) -> Result<String> {
        let metadata = self.manager.get_class_metadata(object.class())?;
        Ok(metadata.read().name.clone())
    }

    fn identity(&self, object: &Object) -> Result<Option<PhpArray>> {
        let unit = self.manager.get_unit_of_work();
        if !unit.is_in_identity_map(object)? {
            return Ok(None);
        }
        unit.get_entity_identifier(object).map(Some)
    }
}

impl std::fmt::Debug for References {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("References")
            .field("count", &self.held.borrow().len())
            .finish_non_exhaustive()
    }
}
