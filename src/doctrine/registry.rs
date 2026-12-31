//! `ManagerRegistry`: the way to the entity manager for the parts of Symfony
//! that read or store entities. A site has one manager.

use std::sync::Arc;

use php2rs_compatibility_tools::value::Thrown;
use php2rs_doctrine_orm::entity_manager_interface::object_manager_of;
use php2rs_doctrine_persistence::{
    Connection, ConnectionRegistry, ManagerRegistry, Managers, ObjectManager, ObjectRepository,
};

use crate::doctrine::Manager;

/// The name of the connection and of the manager.
const NAME: &str = "default";

/// The registry of a request.
pub struct Registry(pub Manager);

impl Registry {
    fn object_manager(&self) -> Arc<dyn ObjectManager> {
        object_manager_of(Arc::clone(&self.0))
    }
}

/// Only the default manager and connection are there.
fn check(kind: &str, name: Option<&str>) -> Result<(), Thrown> {
    match name {
        None | Some(NAME) => Ok(()),
        Some(name) => {
            let message = format!("Doctrine ORM {kind} named \"{name}\" does not exist.");
            Err(Thrown::new("InvalidArgumentException", message, 0))
        }
    }
}

impl ConnectionRegistry for Registry {
    fn get_default_connection_name(&self) -> String {
        NAME.to_owned()
    }

    fn get_connection(&self, name: Option<&str>) -> Result<Connection, Thrown> {
        check("Connection", name)?;
        let connection = Arc::clone(self.0.get_connection());
        Ok(connection as Connection)
    }

    fn get_connections(&self) -> Result<Vec<(String, Connection)>, Thrown> {
        Ok(vec![(NAME.to_owned(), self.get_connection(None)?)])
    }

    fn get_connection_names(&self) -> Vec<(String, String)> {
        let service = "doctrine.dbal.default_connection";
        vec![(NAME.to_owned(), service.to_owned())]
    }
}

impl ManagerRegistry for Registry {
    fn get_default_manager_name(&self) -> String {
        NAME.to_owned()
    }

    fn get_manager(&self, name: Option<&str>) -> Result<Arc<dyn ObjectManager>, Thrown> {
        check("Manager", name)?;
        Ok(self.object_manager())
    }

    fn get_managers(&self) -> Result<Managers, Thrown> {
        Ok(vec![(NAME.to_owned(), self.object_manager())])
    }

    fn reset_manager(&self, name: Option<&str>) -> Result<Arc<dyn ObjectManager>, Thrown> {
        self.0.clear()?;
        self.get_manager(name)
    }

    fn get_manager_names(&self) -> Vec<(String, String)> {
        let service = "doctrine.orm.default_entity_manager";
        vec![(NAME.to_owned(), service.to_owned())]
    }

    fn get_repository(
        &self,
        persistent_object: &str,
        persistent_manager_name: Option<&str>,
    ) -> Result<Arc<dyn ObjectRepository>, Thrown> {
        self.get_manager(persistent_manager_name)?
            .get_repository(persistent_object)
    }

    fn get_manager_for_class(&self, class: &str) -> Result<Option<Arc<dyn ObjectManager>>, Thrown> {
        let is_known = crate::entity::classes()
            .iter()
            .any(|known| known.eq_ignore_ascii_case(class));
        Ok(is_known.then(|| self.object_manager()))
    }
}
