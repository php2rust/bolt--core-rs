//! Port of `src/DataFixtures/BaseFixture.php`: the entities and images that a
//! fixture chooses.

use std::collections::HashMap;

use doctrine_fixtures::References;
use php2rs_compatibility_tools::value::Thrown;
use php2rs_compatibility_tools::value::random::random_int;
use symfony_finder::{Finder, SplFileInfo};

use crate::entity::{Entity, Outcome, Taxonomy};
use crate::files;
use crate::fixtures::array_rand;

/// The files that are images.
const IMAGES: &str = "*.{jpg,png,gif,jpeg,webp,avif}";

/// The names of the entities of a class that `is_wanted` accepts, with their
/// places in the list of all names.
fn names(
    references: &References,
    class: &str,
    is_wanted: impl Fn(&str) -> bool,
) -> (Vec<usize>, Vec<String>) {
    let names = references.names(class).into_iter().enumerate();
    names.filter(|(_, name)| is_wanted(name)).unzip()
}

/// The entity with a name.
pub(super) fn named<T: Entity>(references: &References, name: &str) -> Outcome<T> {
    references.get(name, T::CLASS).map(T::from_object)
}

/// `getRandomReference()`: an entity whose name starts with `prefix`.
pub(super) fn entity<T: Entity>(references: &References, prefix: &str) -> Outcome<T> {
    let (keys, names) = names(references, T::CLASS, |name| name.starts_with(prefix));
    let Some(chosen) = array_rand::one(&keys) else {
        let message = format!("Cannot find any references for entity \"{}\"", T::CLASS);
        return Err(Thrown::new("Exception", message, 0));
    };
    named(references, &names[chosen])
}

/// `getRandomTaxonomies()`.
pub(super) fn taxonomies(
    references: &References,
    kind: &str,
    amount: usize,
) -> Outcome<Vec<Taxonomy>> {
    let part = format!("_{kind}_");
    let (keys, names) = names(references, Taxonomy::CLASS, |name| name.contains(&part));
    if names.is_empty() {
        return Ok(Vec::new());
    }
    let chosen = if amount == 1 {
        array_rand::one(&keys).map(|entry| vec![entry])
    } else {
        array_rand::many(names.len(), amount)
    };
    let Some(chosen) = chosen else {
        let message = "array_rand(): Argument #2 ($num) must be between 1 and the number of \
                       elements in argument #1 ($array)";
        return Err(Thrown::new("ValueError", message, 0));
    };
    let chosen = chosen.iter();
    chosen
        .map(|&entry| named(references, &names[entry]))
        .collect()
}

/// `getImagesIndex()`: the images of a folder and of the folders in it. Of
/// images with the same name, only the last one is there.
pub(super) fn images(folder: &str) -> Outcome<Vec<SplFileInfo>> {
    let folder = files::clean(folder)?;
    let mut finder = Finder::new();
    let found = finder
        .r#in(folder)
        .and_then(|finder| finder.depth("< 3"))
        .and_then(|finder| {
            finder
                .sort_by_name(false)
                .name(IMAGES)
                .files()
                .get_iterator()
        });
    let mut images: Vec<SplFileInfo> = Vec::new();
    let mut places = HashMap::new();
    for image in found.map_err(|error| error.to_thrown())? {
        let image = image.map_err(|error| error.to_thrown())?;
        let place = *places
            .entry(image.get_filename().to_vec())
            .or_insert(images.len());
        if place < images.len() {
            images[place] = image;
        } else {
            images.push(image);
        }
    }
    Ok(images)
}

/// `$imagesIndex->random()`: Laravel does not use the seed for it. Gives the
/// path in the folder of the files.
pub(super) fn image(images: &[SplFileInfo]) -> Outcome<String> {
    let last = i64::try_from(images.len()).unwrap_or(i64::MAX) - 1;
    if last < 0 {
        let message = "The folder of the files has no images. Add an image, or load the fixtures \
                       of the group \"with-images\".";
        return Err(Thrown::new("RuntimeException", message, 0));
    }
    let chosen = usize::try_from(random_int(0, last)?).unwrap_or_default();
    let path = images[chosen].get_relative_pathname();
    Ok(String::from_utf8_lossy(path).replace('\\', "/"))
}
