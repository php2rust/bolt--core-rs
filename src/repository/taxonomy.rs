//! Port of `src/Repository/TaxonomyRepository.php`.

use crate::doctrine::Manager;
use crate::entity::{Entity, Outcome, Taxonomy};
use crate::repository::{all, one, query};
use crate::site;
use crate::support::{arr, str};

/// `factory()`: the taxonomy that the database has, or a new one. Without a
/// name it gets that of the option in the configuration.
pub fn find_or_new(
    manager: &Manager,
    kind: &str,
    slug: &str,
    name: Option<&str>,
    sort_order: i64,
) -> Outcome<Taxonomy> {
    let dql = "SELECT taxonomy FROM Bolt\\Entity\\Taxonomy taxonomy \
               WHERE taxonomy.type = :type AND taxonomy.slug = :slug";
    let parameters = vec![("type", kind.into()), ("slug", slug.into())];
    if let Some(found) = one(&query(manager, dql, parameters))? {
        return Ok(found);
    }
    let name = match name {
        Some(name) => name.to_owned(),
        None => option_name(kind, slug)?,
    };
    let taxonomy = Taxonomy::new()?;
    taxonomy.write("type", kind)?;
    taxonomy.set_slug(slug)?;
    taxonomy.write("name", name)?;
    taxonomy.write("sortorder", sort_order)?;
    Ok(taxonomy)
}

fn option_name(kind: &str, slug: &str) -> Outcome<String> {
    let site = site::current()?;
    let options = site
        .config()
        .taxonomy(kind)
        .and_then(|taxonomy| arr::isset(taxonomy, "options"))
        .map_or_default(arr::cast);
    Ok(arr::isset(&options, slug).map_or_else(|| str::ucfirst(slug), arr::text))
}

/// `findBy(['type' => $kind])`.
pub fn of_kind(manager: &Manager, kind: &str) -> Outcome<Vec<Taxonomy>> {
    let dql = "SELECT taxonomy FROM Bolt\\Entity\\Taxonomy taxonomy WHERE taxonomy.type = :type";
    all(&query(manager, dql, vec![("type", kind.into())]))
}
