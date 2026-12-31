//! Port of `src/Repository/MediaRepository.php`.

use php2rs_compatibility_tools::value::Thrown;
use symfony_filesystem::Path;

use crate::doctrine::Manager;
use crate::entity::{Entity, Media, Outcome, User};
use crate::repository::{all, one, query};

/// `findOneByFullFilename()`: the entry for a file of a location.
pub fn by_filename(manager: &Manager, filename: &str, location: &str) -> Outcome<Option<Media>> {
    let folder = Path::get_directory(filename.as_bytes())
        .map_err(|error| Thrown::new("RuntimeException", error.to_string(), 0))?;
    let name = filename.trim_end_matches('/').rsplit('/').next();
    let dql = "SELECT media FROM Bolt\\Entity\\Media media \
               WHERE media.location = :location AND media.path = :path \
               AND media.filename = :filename";
    one(&query(
        manager,
        dql,
        vec![
            ("location", location.into()),
            ("path", String::from_utf8_lossy(&folder).as_ref().into()),
            ("filename", name.unwrap_or_default().into()),
        ],
    ))
}

/// `find()`.
pub fn by_id(manager: &Manager, id: i64) -> Outcome<Option<Media>> {
    let dql = "SELECT media FROM Bolt\\Entity\\Media media WHERE media.id = :id";
    one(&query(manager, dql, vec![("id", id.into())]))
}

/// `findBy(['author' => $user])`.
pub fn by_author(manager: &Manager, author: &User) -> Outcome<Vec<Media>> {
    let dql = "SELECT media FROM Bolt\\Entity\\Media media WHERE media.author = :author";
    all(&query(manager, dql, vec![("author", author.value())]))
}
