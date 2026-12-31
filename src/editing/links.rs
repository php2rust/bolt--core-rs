//! The taxonomies and the relations of a record: `updateTaxonomy()` and
//! `updateRelation()` of
//! `src/Controller/Backend/ContentEditController.php`.

use php2rs_compatibility_tools::value::compare::loose_equals;
use php2rs_compatibility_tools::value::{Value, ops};

use crate::editing::Editor;
use crate::entity::{Content, Entity, Outcome, Relation};
use crate::repository::relation::{Direction, Visibility};
use crate::repository::{content as contents, relation, taxonomy};
use crate::support::{arr, json};

/// The values of a list that are not empty, with their keys.
fn chosen(posted: &Value) -> Outcome<Vec<(i64, Value)>> {
    let mut chosen = Vec::new();
    for (key, value) in &json::find_array(posted)? {
        if value.is_truthy() {
            let position = ops::to_int(&arr::key_text(key).into());
            chosen.push((position, value.clone()));
        }
    }
    Ok(chosen)
}

fn has(chosen: &[(i64, Value)], value: &Value) -> bool {
    chosen.iter().any(|(_, held)| loose_equals(held, value))
}

/// The ids of the two records of a relation.
fn ends(relation: &Relation) -> Outcome<(Value, Value)> {
    let id = |content: Option<Content>| match content {
        Some(content) => content.read("id"),
        None => Ok(Value::Null),
    };
    Ok((id(relation.source()?)?, id(relation.target()?)?))
}

impl Editor<'_> {
    /// `updateTaxonomy()`.
    pub(super) fn update_taxonomy(
        &self,
        content: &Content,
        kind: &str,
        posted: &Value,
        order: Option<&Value>,
    ) -> Outcome<()> {
        let posted = chosen(posted)?;
        let mut held = Vec::new();
        for current in content.taxonomies(Some(kind))? {
            let slug = current.slug()?.into();
            if !has(&posted, &slug) {
                content.remove_taxonomy(&current)?;
            }
            held.push((0, slug));
        }
        let order = order.map_or(0, ops::to_int);
        for (_, slug) in posted {
            if has(&held, &slug) {
                continue;
            }
            let found = taxonomy::find_or_new(self.manager, kind, &arr::text(&slug), None, 0)?;
            found.write("sortorder", order)?;
            content.add_taxonomy(&found)?;
        }
        Ok(())
    }

    /// `updateRelation()`: `kind` is the content type of the other records.
    pub(super) fn update_relations(
        &self,
        content: &Content,
        kind: &str,
        posted: &Value,
    ) -> Outcome<()> {
        let posted = chosen(posted)?;
        let current = relation::of_content(
            self.manager,
            content,
            Some(kind),
            None,
            Visibility::All,
            Direction::Both,
        )?;
        let mut kept = Vec::new();
        for relation in current {
            let (from, to) = ends(&relation)?;
            if has(&posted, &from) || has(&posted, &to) {
                kept.push((relation, from, to));
                continue;
            }
            if let Some(target) = relation.target()? {
                target.remove_relation_to(&relation)?;
            }
            if let Some(source) = relation.source()? {
                source.remove_relation_from(&relation)?;
            }
            self.remove(&relation)?;
        }
        for (position, id) in posted {
            let known = kept
                .iter()
                .find(|(_, from, to)| loose_equals(from, &id) || loose_equals(to, &id));
            if let Some((relation, ..)) = known {
                relation.write("position", position)?;
                continue;
            }
            let Some(target) = contents::by_id(self.manager, ops::to_int(&id))? else {
                continue;
            };
            let relation = Relation::new(content, &target)?;
            relation.write("position", position)?;
            self.manager.persist(relation.object())?;
        }
        Ok(())
    }
}
