//! Port of `src/Doctrine/TablePrefix.php`: the names of the tables of Bolt
//! start with a prefix.

use std::any::Any;

use php2rs_compatibility_tools::value::PhpArray;
use php2rs_doctrine_event_manager::{EventArgs, EventListener, ListenerError};
use php2rs_doctrine_orm::event::LoadClassMetadataEventArgs;
use php2rs_doctrine_orm::mapping::ClassMetadata;

use crate::entity::field_translation::FieldTranslation;
use crate::entity::{Entity, Outcome};

/// Changes the names of the tables when the ORM reads the mapping.
pub struct TablePrefix {
    prefix: String,
}

impl TablePrefix {
    /// The prefix gets a `_` at its end, if it has none.
    pub fn new(prefix: &str) -> Self {
        let mut prefix = prefix.to_owned();
        if !prefix.is_empty() && !prefix.ends_with('_') {
            prefix.push('_');
        }
        Self { prefix }
    }

    fn apply(&self, metadata: &ClassMetadata) -> Outcome<()> {
        let mut metadata = metadata.write();
        if !metadata.is_inheritance_type_single_table()
            || metadata.name == metadata.root_entity_name
        {
            let name = format!("{}{}", self.prefix, metadata.get_table_name()?);
            metadata.set_primary_table(&PhpArray::from_iter([("name", name.as_str().into())]));
        }
        let owned: Vec<String> = metadata
            .association_mappings
            .iter()
            .filter(|(_, mapping)| mapping.is_many_to_many_owning_side())
            .map(|(name, _)| name.to_owned())
            .collect();
        for name in owned {
            let mapping = metadata.association_mappings.get_mut(&name);
            if let Some(table) = mapping.and_then(|mapping| mapping.join_table.as_mut()) {
                table.name = format!("{}{}", self.prefix, table.name);
            }
        }
        drop(metadata);
        Ok(())
    }
}

/// `Knp\DoctrineBehaviors\EventSubscriber\TranslatableEventSubscriber`: a
/// field has one translation for each language.
fn add_unique_translation(metadata: &ClassMetadata) -> Outcome<()> {
    let mut metadata = metadata.write();
    let name = format!("{}_unique_translation", metadata.get_table_name()?);
    let columns = PhpArray::list(["translatable_id".into(), "locale".into()]);
    let constraint = PhpArray::from_iter([("columns", columns.into())]);
    let mut constraints = PhpArray::new();
    constraints.insert(name, constraint.into());
    let table = PhpArray::from_iter([("uniqueConstraints", constraints.into())]);
    metadata.set_primary_table(&table);
    drop(metadata);
    Ok(())
}

impl EventListener for TablePrefix {
    fn call(&self, _event_name: &str, event_args: &dyn EventArgs) -> Result<(), ListenerError> {
        let arguments: &dyn Any = event_args;
        if let Some(arguments) = arguments.downcast_ref::<LoadClassMetadataEventArgs>() {
            let metadata = arguments.get_class_metadata();
            self.apply(metadata)?;
            if metadata.read().name == FieldTranslation::CLASS {
                add_unique_translation(metadata)?;
            }
        }
        Ok(())
    }
}
