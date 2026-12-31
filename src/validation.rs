//! Port of `src/Validator/ContentValidator.php` and
//! `ContentTypeConstraintLoader.php`: checks a record with the constraints
//! that its content type has in `contenttypes.yaml`.

use std::sync::Arc;

use php2rs_compatibility_tools::value::{Key, PhpArray, Value, php_array};
use symfony_validator::constraint_violation_list::ConstraintViolationList;
use symfony_validator::constraints::Common;
use symfony_validator::constraints::all::All;
use symfony_validator::constraints::callback::{Callback, CallbackTarget};
use symfony_validator::constraints::collection::{Collection, CollectionOptions, Field};
use symfony_validator::constraints::composite::Nested;
use symfony_validator::constraints::existence::Optional;
use symfony_validator::context::execution_context::{ExecutionContext, TranslatorRef};
use symfony_validator::exception::Error;
use symfony_validator::mapping::loader::AbstractLoader;
use symfony_validator::validator::{ConstraintObject, Constraints, ValidatorInterface};
use symfony_validator::{ConstraintRef, validation};

use crate::entity::{Content, Entity, Outcome};
use crate::site;
use crate::support::arr;
use crate::support::collection::unwrap;

pub mod user;

type Checked<T> = Result<T, Error>;

/// The domain of the messages of the constraints.
const DOMAIN: &str = "validators";

/// `validate()`. Without a translator the messages are in English.
pub fn validate(
    record: &Content,
    translator: Option<TranslatorRef>,
) -> Outcome<ConstraintViolationList> {
    let types = site::current()?.section("contenttypes");
    let name = record.content_type()?;
    let definition = arr::isset(&types, &name).map_or_default(arr::cast);
    let value = php_array![
        "fields" => record.field_values()?,
        "taxonomy" => record.taxonomy_values()?,
        "relations" => related(record)?,
    ];
    let mut builder = validation::create_validator_builder();
    if let Some(translator) = translator {
        builder
            .set_translator(translator)
            .set_translation_domain(Some(DOMAIN));
    }
    constraints(&definition)
        .and_then(|constraint| {
            let constraint = Some(Constraints::One(constraint));
            builder
                .get_validator()
                .validate(&value.into(), constraint, None)
        })
        .map_err(|error| error.to_thrown())
}

/// `relationsToMap()`: the ids of the related records of each content type.
fn related(record: &Content) -> Outcome<PhpArray> {
    let mut found = PhpArray::new();
    for relation in record.relations_from()? {
        let Some(to) = relation.target()? else {
            continue;
        };
        let name = to.content_type()?;
        let mut ids = arr::isset(&found, &name).map_or_default(arr::cast);
        ids = PhpArray::list(ids.values().cloned().chain([to.read("id")?]));
        found.insert(name.as_str(), ids.into());
    }
    Ok(found)
}

/// The entry `name` of a definition as an array.
fn section(definition: &PhpArray, name: &str) -> PhpArray {
    arr::isset(definition, name).map_or_default(|value| arr::cast(&unwrap(value)))
}

/// `getConstraints()`.
fn constraints(definition: &PhpArray) -> Checked<ConstraintRef> {
    let mut relations = Vec::new();
    for (name, relation) in &section(definition, "relations") {
        if let Some(limit) = limit(&arr::cast(&unwrap(relation)))? {
            relations.push((name.clone(), Field::from(vec![limit])));
        }
    }
    let parts = vec![
        (Key::from("fields"), field(&of_fields(definition)?)),
        (Key::from("relations"), Field::from(open(relations)?)),
    ];
    open(parts)
}

/// `new Assert\Collection(['allowExtraFields' => true])`.
fn open(fields: Vec<(Key, Field)>) -> Checked<ConstraintRef> {
    let options = CollectionOptions {
        allow_extra_fields: Some(true),
        ..CollectionOptions::default()
    };
    Ok(Arc::new(Collection::new(Some(fields), options)?))
}

/// What `new Assert\Collection()` makes of the constraints of a field.
fn field(constraints: &Value) -> Field {
    match constraints {
        Value::Null => Field::Null,
        Value::Array(list) => Field::List(list.values().map(nested).collect()),
        one => Field::One(nested(one)),
    }
}

fn nested(value: &Value) -> Nested {
    let constraint = value
        .as_object()
        .and_then(|object| object.downcast_ref::<ConstraintObject>());
    constraint.map_or_else(
        || Nested::Value(value.clone()),
        |constraint| Nested::Constraint(Arc::clone(&constraint.0)),
    )
}

/// `count_constraint`: how many items a collection or a relation can have.
fn limit(definition: &PhpArray) -> Checked<Option<ConstraintRef>> {
    let options = section(definition, "count_constraint");
    if options.is_empty() {
        return Ok(None);
    }
    let options = parse_nodes(&options)?;
    AbstractLoader::default()
        .new_constraint("Count", options.into())
        .map(Some)
}

/// `getFieldConstraints()`: a list of constraints, one constraint or `null`.
fn of_fields(definition: &PhpArray) -> Checked<Value> {
    let own = section(definition, "constraints");
    if arr::isset(definition, "fields").is_none() && arr::isset(definition, "constraints").is_some()
    {
        return Ok(if own.is_empty() {
            Value::Null
        } else {
            parse_nodes(&own)?.into()
        });
    }
    let mut found = Vec::new();
    for (name, item) in &section(definition, "fields") {
        let item = arr::cast(&unwrap(item));
        let own = section(&item, "constraints");
        let own = parse_nodes(&own)?;
        let mut constraints = (!own.is_empty()).then(|| field(&own.into()));
        match arr::text_of(&item, "type").as_str() {
            "set" => {
                let inner = of_fields(&item)?;
                if !inner.is_null() {
                    constraints = Some(field(&inner));
                }
            }
            "collection" => {
                let mut both: Vec<_> = limit(&item)?.into_iter().collect();
                both.push(items(&item)?);
                constraints = Some(Field::from(both));
            }
            _ => {}
        }
        found.extend(constraints.map(|constraints| (name.clone(), constraints)));
    }
    if found.is_empty() {
        return Ok(Value::Null);
    }
    open(found).map(ConstraintObject::value)
}

/// The constraint for the items of a collection. Each item has the
/// constraints of its own name.
fn items(definition: &PhpArray) -> Checked<ConstraintRef> {
    let mut lookup = PhpArray::new();
    for (name, item) in &section(definition, "fields") {
        let constraints = of_fields(&arr::cast(&unwrap(item)))?;
        if !constraints.is_null() {
            lookup.insert(name.clone(), constraints);
        }
    }
    let check = move |item: &Value, context: &mut ExecutionContext, _: &Value| -> Checked<()> {
        let item = arr::cast(item);
        let name = arr::text_of(&item, "name");
        let Some(constraints) = arr::isset(&lookup, &name) else {
            return Ok(());
        };
        let value = item.get_bytes(b"value").cloned().unwrap_or_default();
        let constraints = Constraints::from_value(constraints)?;
        let validator = context.get_validator();
        validator
            .in_context(context)
            .validate(&value, constraints, None)
    };
    let callback: ConstraintRef = Arc::new(Callback::new(
        CallbackTarget::closure(check),
        Common::default(),
    ));
    let all: ConstraintRef = Arc::new(All::new(vec![callback.into()], Common::default())?);
    // A collection without items is valid.
    Ok(Arc::new(Optional::new(
        vec![all.into()],
        Common::default(),
    )?))
}

/// `parseNodes()`: an entry of a list with one key is a constraint.
fn parse_nodes(nodes: &PhpArray) -> Checked<PhpArray> {
    let mut values = PhpArray::new();
    for (name, node) in nodes {
        let Value::Array(children) = unwrap(node) else {
            values.insert(name.clone(), node.clone());
            continue;
        };
        let only = children.iter().next().filter(|_| children.len() == 1);
        if let (Key::Int(_), Some((constraint, options))) = (name, only) {
            let options = match unwrap(options) {
                Value::Array(options) => parse_nodes(&options)?.into(),
                other => other,
            };
            let constraint =
                AbstractLoader::default().new_constraint(&arr::key_text(constraint), options)?;
            // The list before it has one entry less, so there is a next key.
            let _ = values.push(ConstraintObject::value(constraint));
        } else {
            values.insert(name.clone(), parse_nodes(&children)?.into());
        }
    }
    Ok(values)
}
