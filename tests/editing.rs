//! The forms of the editor, stored and checked as in PHP
//! (`scripts/record/forms.php`).

use bolt::editing::Editor;
use bolt::entity::{Content, Entity, Outcome};
use bolt::repository::content;
use bolt::support::arr;
use bolt::{site, validation};
use php2rs_compatibility_tools::date::object::date_of;
use php2rs_compatibility_tools::value::{PhpArray, Value, ops, php_array};
use php2rs_doctrine_orm::run_now::run_now;
use rstest::rstest;

use crate::reference::{Reference, recorded, to_json};

/// The record of a case: one from the database, or a new one.
fn record_of(case: &PhpArray, editor: &Editor<'_>) -> Outcome<Content> {
    match case.get_bytes(b"id") {
        Some(id) => Ok(content::by_id(editor.manager, ops::to_int(id))?.unwrap()),
        None => editor.new_record(&arr::text_of(case, "type")),
    }
}

/// What the constraints have against the record.
fn errors(record: &Content) -> Outcome<PhpArray> {
    let errors = validation::validate(record, None)?;
    Ok(PhpArray::list(errors.iter().map(|error| {
        let message = error.get_message().to_value();
        Value::from(PhpArray::list([error.get_property_path().into(), message]))
    })))
}

/// Stores the record of a form, and gives it as the database then has it.
fn send(case: &PhpArray, reference: &Reference) -> Outcome<PhpArray> {
    let manager = &reference.manager;
    let form = arr::cast(case.get_bytes(b"form").unwrap());
    let editor = Editor {
        manager,
        site: &*site::current()?,
    };
    let record = record_of(case, &editor)?;
    editor.apply(&record, &form)?;
    let errors = errors(&record)?;
    manager.persist(record.object())?;
    run_now(manager.flush())?;
    let id = record.id()?.unwrap();
    manager.clear()?;

    let record = content::by_id(manager, id)?.unwrap();
    let mut taxonomies = Vec::new();
    for taxonomy in record.taxonomies(None)? {
        taxonomies.push(format!("{}/{}", taxonomy.kind()?, taxonomy.slug()?));
    }
    taxonomies.sort();
    let mut relations = Vec::new();
    for relation in record.relations_from()? {
        relations.push(relation.target()?.unwrap().read("id")?);
    }
    let date = |name: &str| -> Outcome<Value> {
        let date = date_of(&record.date(name)?).map(|date| date.format("c"));
        Ok(date.map_or(Value::Null, Value::from))
    };
    let mut result = php_array![
        "id" => id,
        "title" => record.read("title")?,
        "status" => record.status()?,
    ];
    if form.contains_key(&"publishedAt".into()) {
        result.insert("published", date("publishedAt")?);
    }
    result.insert("depublished", date("depublishedAt")?);
    result.insert("fields", record.field_values()?.into());
    let taxonomies = taxonomies.into_iter().map(Value::from);
    result.insert("taxonomies", PhpArray::list(taxonomies).into());
    result.insert("relations", PhpArray::list(relations).into());
    result.insert("errors", errors.into());
    manager.clear()?;
    Ok(result)
}

#[rstest]
fn forms_are_stored_and_checked_as_in_php() {
    let reference = Reference::with_configuration("forms", "en");

    // One case after the other: the last one of a record finds its changes.
    let mut records = PhpArray::new();
    for (name, case) in &recorded("editing/forms") {
        let stored = send(&arr::cast(case), &reference).unwrap();
        records.insert(name.clone(), stored.into());
    }

    assert_eq!(to_json(records), to_json(recorded("editing/records")));
}
