//! Port of `Purger/ORMPurger.php`: deletes the rows of all entities.

use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

use php2rs_compatibility_tools::value::PhpArray;
use php2rs_doctrine_dbal::ParameterTypes;
use php2rs_doctrine_dbal::schema::Identifier;
use php2rs_doctrine_orm::exception::from_dbal;
use php2rs_doctrine_orm::mapping::ClassMetadata;
use php2rs_doctrine_orm::run_now::run_now;
use php2rs_doctrine_persistence::mapping::AbstractClassMetadataFactory as _;

use crate::{Manager, Result};

/// How to delete the rows.
#[derive(Clone, Debug, Default)]
pub struct Purger {
    /// The tables that keep their rows.
    pub excluded: Vec<String>,
    /// `TRUNCATE` in place of `DELETE`.
    pub truncate: bool,
}

type Class = Arc<ClassMetadata>;

/// `TopologicalSorter`: the classes and, for each one, those that come before.
#[derive(Default)]
struct Sorter {
    names: Vec<String>,
    classes: BTreeMap<String, Class>,
    links: BTreeMap<String, Vec<String>>,
    visited: HashSet<String>,
    sorted: Vec<Class>,
}

impl Sorter {
    fn add(&mut self, name: &str, class: Class) {
        if !self.classes.contains_key(name) {
            self.names.push(name.to_owned());
            self.classes.insert(name.to_owned(), class);
        }
    }

    fn link(&mut self, from: &str, to: &str) {
        let links = self.links.entry(from.to_owned()).or_default();
        links.push(to.to_owned());
    }

    fn visit(&mut self, name: &str) {
        if !self.visited.insert(name.to_owned()) {
            return;
        }
        for link in self.links.get(name).cloned().unwrap_or_default() {
            self.visit(&link);
        }
        if let Some(class) = self.classes.get(name) {
            self.sorted.push(Arc::clone(class));
        }
    }

    fn sort(mut self) -> Vec<Class> {
        for name in self.names.clone() {
            self.visit(&name);
        }
        self.sorted
    }
}

impl Purger {
    /// `getCommitOrder()`: each class after those that it refers to.
    fn commit_order(manager: &Manager) -> Result<Vec<Class>> {
        let mut sorter = Sorter::default();
        for class in manager.get_metadata_factory().get_all_metadata()? {
            let (name, parents, targets) = {
                let read = class.read();
                if read.is_mapped_superclass || read.is_embedded_class {
                    continue;
                }
                let associations = read.association_mappings.values();
                let owning = associations.filter(|association| association.is_owning_side());
                let targets: Vec<String> = owning.map(|each| each.target_entity.clone()).collect();
                (read.name.clone(), read.parent_classes.clone(), targets)
            };
            sorter.add(&name, class);
            for parent in parents {
                sorter.add(&parent, manager.get_class_metadata(&parent)?);
                sorter.link(&name, &parent);
            }
            for target in targets {
                let metadata = manager.get_class_metadata(&target)?;
                let parents = metadata.read().parent_classes.clone();
                sorter.add(&target, metadata);
                sorter.link(&target, &name);
                for parent in parents {
                    sorter.add(&parent, manager.get_class_metadata(&parent)?);
                    sorter.link(&parent, &name);
                }
            }
        }
        let mut names = sorter.sort();
        names.reverse();
        Ok(names)
    }

    /// `getPurgeStatements()`.
    pub fn statements(&self, manager: &Manager) -> Result<Vec<String>> {
        let order = Self::commit_order(manager)?;
        let connection = manager.get_connection();
        let platform = run_now(async {
            let platform = connection.get_database_platform().await;
            platform.map_err(|error| from_dbal(&error))
        })?;
        let quotes = manager.get_configuration().get_quote_strategy();
        let mut tables = Vec::new();
        for class in &order {
            let read = class.read();
            for association in read.association_mappings.values() {
                if association.is_many_to_many_owning_side() {
                    tables.push(quotes.get_join_table_name(association, &read, platform));
                }
            }
        }
        for class in order.iter().rev() {
            let read = class.read();
            let has_table = !read.is_embedded_class
                && !read.is_mapped_superclass
                && (!read.is_inheritance_type_single_table() || read.name == read.root_entity_name);
            if has_table {
                tables.push(quotes.get_table_name(&read, platform));
            }
        }
        let filter = connection.get_configuration().get_schema_assets_filter();
        let tables = tables.into_iter();
        let tables = tables.filter(|table| !self.excluded.contains(table) && filter(table));
        let statements = tables.map(|table| {
            if self.truncate {
                return Ok(platform.get_truncate_table_sql(&table, true));
            }
            let name = Identifier::new(&table, false).get_object_name();
            let name = name.map_err(|error| from_dbal(&error))?;
            Ok(format!("DELETE FROM {}", name.to_sql(platform)))
        });
        statements.collect()
    }

    /// `purge()`.
    pub fn purge(&self, manager: &Manager) -> Result<()> {
        let connection = manager.get_connection();
        let (parameters, types) = (PhpArray::new(), ParameterTypes::new());
        for statement in self.statements(manager)? {
            run_now(async {
                let done = connection.execute_statement(&statement, &parameters, &types);
                done.await.map_err(|error| from_dbal(&error))
            })?;
        }
        Ok(())
    }
}
