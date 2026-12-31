//! Port of `Loader.php` and of `SymfonyFixturesLoader.php` of the bundle: the
//! order of the fixtures, and those of a group.

use std::collections::HashSet;

use crate::{Fixture, Result, exception};

type Fixtures<'a> = Vec<&'a dyn Fixture>;

fn find<'a>(fixtures: &[&'a dyn Fixture], class: &str) -> Option<&'a dyn Fixture> {
    fixtures.iter().copied().find(|each| each.class() == class)
}

/// `addFixture()`: a fixture, then those that it depends on.
fn add<'a>(
    all: &[&'a dyn Fixture],
    fixture: &'a dyn Fixture,
    added: &mut Fixtures<'a>,
) -> Result<()> {
    if find(added, fixture.class()).is_some() {
        return Ok(());
    }
    added.push(fixture);
    for class in fixture.dependencies() {
        let Some(dependency) = find(all, class) else {
            let message = format!(
                "The \"{class}\" fixture class is trying to be loaded, but is not available. Make \
                 sure this class is defined as a service and tagged with \"doctrine.fixture.orm\"."
            );
            return Err(exception("LogicException", message));
        };
        add(all, dependency, added)?;
    }
    Ok(())
}

/// `getFixtures()`: first the fixtures without dependencies, then each other
/// one after those that it depends on.
fn in_order<'a>(all: &[&'a dyn Fixture]) -> Result<Fixtures<'a>> {
    let mut added = Fixtures::new();
    for fixture in all {
        add(all, *fixture, &mut added)?;
    }
    let (mut ordered, mut waiting): (Fixtures<'a>, Fixtures<'a>) = added
        .into_iter()
        .partition(|fixture| fixture.dependencies().is_empty());
    while !waiting.is_empty() {
        let count = waiting.len();
        let mut later = Fixtures::new();
        for fixture in waiting {
            let mut dependencies = fixture.dependencies().iter();
            if dependencies.all(|class| find(&ordered, class).is_some()) {
                ordered.push(fixture);
            } else {
                later.push(fixture);
            }
        }
        if later.len() == count {
            let classes: Vec<&str> = later.iter().map(|fixture| fixture.class()).collect();
            let message = format!(
                "Classes \"{}\" have produced a CircularReferenceException. An example of this \
                 problem would be the following: Class C has class B as its dependency. Then, \
                 class B has class A has its dependency. Finally, class A has class C as its \
                 dependency. This case would produce a CircularReferenceException.",
                classes.join(",")
            );
            let class = "Doctrine\\Common\\DataFixtures\\Exception\\CircularReferenceException";
            return Err(exception(class, message));
        }
        waiting = later;
    }
    Ok(ordered)
}

/// `collectDependencies()`.
fn collect<'a>(all: &[&'a dyn Fixture], class: &'a str, classes: &mut HashSet<&'a str>) {
    if !classes.insert(class) {
        return;
    }
    if let Some(fixture) = find(all, class) {
        for dependency in fixture.dependencies() {
            collect(all, dependency, classes);
        }
    }
}

/// The fixtures of the groups with what they depend on, or all fixtures when
/// there is no group.
pub fn select<'a>(all: &[&'a dyn Fixture], groups: &[String]) -> Result<Fixtures<'a>> {
    let mut ordered = in_order(all)?;
    if groups.is_empty() {
        return Ok(ordered);
    }
    let mut classes = HashSet::new();
    for fixture in all {
        let class = fixture.class();
        let short = class.rsplit('\\').next().unwrap_or(class);
        let has = |group: &String| group == short || fixture.groups().contains(&group.as_str());
        if groups.iter().any(has) {
            collect(all, class, &mut classes);
        }
    }
    ordered.retain(|fixture| classes.contains(fixture.class()));
    Ok(ordered)
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::select;
    use crate::{Fixture, Manager, References, Result};

    struct Named(
        &'static str,
        &'static [&'static str],
        &'static [&'static str],
    );

    impl Fixture for Named {
        fn class(&self) -> &str {
            self.0
        }

        fn dependencies(&self) -> &[&str] {
            self.1
        }

        fn groups(&self) -> &[&str] {
            self.2
        }

        fn load(&self, _manager: &Manager, _references: &References) -> Result<()> {
            Ok(())
        }
    }

    #[rstest]
    #[case::all(&[], "App\\D App\\C App\\B App\\A")]
    #[case::group(&["small"], "App\\D App\\B")]
    #[case::class(&["C"], "App\\D App\\C")]
    #[case::unknown(&["nothing"], "")]
    fn selects(#[case] groups: &[&str], #[case] expected: &str) {
        let fixtures = [
            Named("App\\A", &["App\\C", "App\\D"], &[]),
            Named("App\\B", &["App\\D"], &["small"]),
            Named("App\\C", &["App\\D"], &["large"]),
            Named("App\\D", &[], &["large"]),
        ];
        let fixtures: Vec<&dyn Fixture> = fixtures.iter().map(|each| each as _).collect();
        let groups: Vec<String> = groups.iter().map(|&group| group.to_owned()).collect();
        let selected = select(&fixtures, &groups).expect("a correct order");
        let classes: Vec<&str> = selected.iter().map(|each| each.class()).collect();
        assert_eq!(classes.join(" "), expected);
    }

    #[test]
    fn refuses_a_circle() {
        let fixtures = [
            Named("App\\A", &["App\\B"], &[]),
            Named("App\\B", &["App\\A"], &[]),
        ];
        let fixtures: Vec<&dyn Fixture> = fixtures.iter().map(|each| each as _).collect();
        assert!(select(&fixtures, &[]).is_err());
    }
}
