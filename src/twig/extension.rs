//! Port of `src/Twig/ExtensionExtension.php`.

use php2rs_compatibility_tools::value::{PhpArray, Value};
use twig::runtime::{Call, R};

use crate::site;
use crate::support::collection::{COLLECTION, Collection};
use crate::twig::Arguments;

/// `getExtensions()`.
pub fn all(_: &Call<'_>, _: Vec<Value>) -> R {
    let services = site::current()?.services()?;
    let rows = services.extensions().iter().map(|extension| {
        let mut row = PhpArray::new();
        row.insert("package", extension.package.as_str().into());
        row.insert("class", extension.class.as_str().into());
        row.insert("name", extension.name.as_str().into());
        Value::from(row)
    });
    Ok(Collection::value(COLLECTION, PhpArray::list(rows)))
}

/// `extensionExists()`, the function and the test.
pub fn exists(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let name = Arguments(arguments).text(0)?;
    let services = site::current()?.services()?;
    let exists = services
        .extensions()
        .iter()
        .any(|extension| [&extension.package, &extension.class, &extension.name].contains(&&name));
    Ok(exists.into())
}
