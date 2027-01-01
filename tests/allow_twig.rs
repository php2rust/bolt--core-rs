//! Twig code in the content of a field (`allow_twig`): the texts of
//! `tests/data/allow_twig/texts.json`, compared with what PHP gives
//! (`scripts/record/allow_twig.php`).

use bolt::entity::{Content, Field, Outcome};
use bolt::repository::content;
use bolt::site;
use bolt::support::arr;
use php2rs_compatibility_tools::value::{PhpArray, Value};
use rstest::rstest;

use crate::reference::{recorded, to_json};
use crate::templates::{kernel, request};

/// The definition of the field in `scripts/record/allow_twig.php`.
fn definition(own: (&str, bool)) -> PhpArray {
    let mut definition = PhpArray::from_iter([
        ("type", Value::from("html")),
        ("allow_twig", true.into()),
        ("allow_html", true.into()),
        ("sanitise", false.into()),
    ]);
    definition.insert(own.0, Value::from(own.1));
    definition
}

/// The record of the request.
fn record() -> Outcome<Content> {
    let services = site::current()?.services()?;
    Ok(content::by_id(services.manager(), 29)?.unwrap())
}

/// What a template gets from a field of the record.
fn twig_value(text: &str, definition: &PhpArray) -> Outcome<Value> {
    let field = Field::from_definition(definition, "text", "")?;
    field.set_content(Some(&record()?))?;
    field.set_value(text.into())?;
    field.twig_value()
}

/// The values of these texts, or the messages of the errors.
fn values(names: &PhpArray, own: (&str, bool)) -> PhpArray {
    let texts = recorded("allow_twig/texts");
    let definition = definition(own);
    let values = kernel().with_templates(&request(), |_| {
        names
            .iter()
            .map(|(name, _)| {
                let text = arr::text(texts.get(name).unwrap());
                let value = match twig_value(&text, &definition) {
                    Ok(value) => arr::text(&value).into(),
                    Err(error) => {
                        PhpArray::from_iter([("error", Value::from(error.to_string()))]).into()
                    }
                };
                (name.clone(), value)
            })
            .collect()
    });
    values.unwrap().unwrap()
}

#[rstest]
#[case::with_twig("on", ("allow_twig", true))]
#[case::cleaned_first("sanitised", ("sanitise", true))]
#[case::without_twig("off", ("allow_twig", false))]
fn a_field_gives_what_php_gives(#[case] name: &str, #[case] own: (&str, bool)) {
    let results = recorded("allow_twig/results");
    let results = results.get(&name.into()).unwrap().as_array().unwrap();

    let values = values(results, own);

    assert_eq!(to_json(values), to_json(results.clone()));
}

/// PHP stops at its `memory_limit`. The port must not stop, because one
/// program answers all visitors.
#[rstest]
fn a_field_that_shows_itself_is_an_error() {
    let definition = definition(("allow_twig", true));

    let error = kernel().with_templates(&request(), |_| {
        let record = record().unwrap();
        let field = record.field("title").unwrap();
        field.set_definition("title", definition).unwrap();
        field.set_value("{{ record.title }}".into()).unwrap();
        field.twig_value().unwrap_err()
    });

    let message = error.unwrap().unwrap().to_string();
    assert_eq!(
        message,
        "LogicException: A field with Twig code shows itself."
    );
}
