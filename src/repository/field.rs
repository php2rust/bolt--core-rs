//! Port of `src/Repository/FieldRepository.php`. The factory of the fields is
//! [`Field::from_definition`].

use crate::doctrine::Manager;
use crate::doctrine::dialect::Dialect;
use crate::entity::field::kind::Role;
use crate::entity::{Field, Outcome};
use crate::repository::{all, query};

/// `findAllBySlug()`: the fields for a slug, of all content types.
pub fn all_by_slug(manager: &Manager, slug: &str) -> Outcome<Vec<Field>> {
    let value = Dialect::of(&**manager).first_text("translations.value");
    let dql = format!(
        "SELECT field, translations FROM Bolt\\Entity\\Field field \
         INNER JOIN field.translations translations \
         WHERE {value} = :slug AND field INSTANCE OF Bolt\\Entity\\Field\\SlugField"
    );
    all(&query(manager, &dql, vec![("slug", slug.into())]))
}

/// `findAllByParent()`: the fields in a set or in a collection.
pub fn children_of(manager: &Manager, parent: &Field) -> Outcome<Vec<Field>> {
    if !parent.is(Role::Parent) || parent.is_new()? {
        return Ok(Vec::new());
    }
    let dql = "SELECT field FROM Bolt\\Entity\\Field field \
               WHERE field.parent = :parentId ORDER BY field.sortorder ASC";
    all(&query(manager, dql, vec![("parentId", parent.id()?)]))
}
