//! Port of `src/Twig/JsonExtension.php` and of the `Groups` attributes of the
//! entities: a record as the scripts of the control panel and the API read it.

use std::sync::{Arc, LazyLock};

use php2rs_compatibility_tools::php_array;
use php2rs_compatibility_tools::value::{PhpArray, Thrown, Value};
use symfony_doctrine_bridge::entity_classes;
use symfony_serializer::encoder::JsonEncoder;
use symfony_serializer::encoder::csv_encoder::CsvEncoder;
use symfony_serializer::encoder::xml_encoder::XmlEncoder;
use symfony_serializer::encoder::yaml_encoder::YamlEncoder;
use symfony_serializer::mapping::factory::ClassMetadataFactory;
use symfony_serializer::mapping::loader::AttributeLoader;
use symfony_serializer::normalizer::{
    DateTimeNormalizer, JsonSerializableNormalizer, NormalizerInterface, ObjectNormalizer,
    ObjectNormalizerArgs,
};
use symfony_serializer::php::attribute::{self, Attribute, ClassAttributes};
use symfony_serializer::{Component, Error, Serializer};

use crate::entity::{Content, Entity, Field, Outcome, Relation, Taxonomy, User};
use crate::presentation;

const GROUPS: &str = "Symfony\\Component\\Serializer\\Attribute\\Groups";
const SERIALIZED_NAME: &str = "Symfony\\Component\\Serializer\\Attribute\\SerializedName";

/// Which parts of a record its array has.
#[derive(Clone, Debug)]
pub struct Options {
    /// Whether the array has the definition of the content type.
    pub with_definition: bool,
    /// The language of the texts, empty for the language of the request.
    pub locale: String,
}

type Members = Vec<(String, Vec<Attribute>)>;

/// Members in the same groups.
fn members(names: &[&str], groups: &[&str]) -> Members {
    let groups = PhpArray::list(groups.iter().map(|&group| group.into()));
    let attribute = Attribute::new(GROUPS, PhpArray::list([groups.into()]));
    let member = |&name: &&str| (name.to_owned(), vec![attribute.clone()]);
    names.iter().map(member).collect()
}

fn declare(class: &str, properties: &[Members], methods: &[Members]) {
    entity_classes::declare(class);
    let attributes = ClassAttributes {
        class: Vec::new(),
        properties: properties.concat(),
        methods: methods.concat(),
    };
    attribute::declare(class, attributes);
}

fn declare_entities() {
    let all = ["get_content", "api_write"];
    let columns = [
        "id",
        "contentType",
        "status",
        "createdAt",
        "modifiedAt",
        "publishedAt",
        "depublishedAt",
    ];
    let computed = [
        "getFieldValues",
        "getTaxonomyValues",
        "getAuthorName",
        "getExtras",
    ];
    declare(
        Content::CLASS,
        &[members(&columns, &all), members(&["fields"], &all[1..])],
        &[
            members(&["getDefinition"], &["get_definition"]),
            members(&computed, &all[..1]),
        ],
    );
    let mut value = members(&["getApiValue"], &["get_field"]);
    for (_, attributes) in &mut value {
        let name = PhpArray::list(["value".into()]);
        attributes.push(Attribute::new(SERIALIZED_NAME, name));
    }
    declare(
        Field::CLASS,
        &[
            members(&["name"], &["get_field", "api_write"]),
            members(&["content"], &["api_write"]),
        ],
        &[
            members(&["getDefinition"], &["get_field"]),
            value,
            members(&["setValue"], &["api_write"]),
            members(&["getType"], &["get_field"]),
        ],
    );
    declare(
        Taxonomy::CLASS,
        &[
            members(&["id"], &["public"]),
            members(&["type", "slug", "name"], &["get_content", "public"]),
            members(&["sortorder"], &["public"]),
        ],
        &[members(&["getDefinition"], &["get_definition"])],
    );
    let account = ["username", "email", "roles", "lastseenAt", "locale"];
    declare(
        User::CLASS,
        &[
            members(&["id"], &["get_user"]),
            members(&["displayName"], &["get_content", "get_user"]),
            members(&account, &["get_user"]),
        ],
        &[],
    );
    declare(
        Relation::CLASS,
        &[members(&["fromContent", "toContent"], &["get_relation"])],
        &[],
    );
}

fn create() -> Result<Arc<Serializer>, Error> {
    declare_entities();
    let loader = Arc::new(AttributeLoader::default());
    let objects = ObjectNormalizer::new(ObjectNormalizerArgs {
        class_metadata_factory: Some(Arc::new(ClassMetadataFactory::new(loader))),
        ..ObjectNormalizerArgs::default()
    })?;
    Serializer::new(
        vec![
            Arc::new(DateTimeNormalizer::default()),
            Arc::new(JsonSerializableNormalizer::new(
                None,
                None,
                &PhpArray::new(),
            )?),
            Arc::new(objects),
        ],
        vec![
            Arc::new(XmlEncoder::default()),
            Arc::new(JsonEncoder::default()),
            Arc::new(YamlEncoder::new(&PhpArray::new())?),
            Arc::new(CsvEncoder::default()),
        ],
        PhpArray::new(),
    )
}

fn serializer() -> Outcome<&'static Arc<Serializer>> {
    static SERIALIZER: LazyLock<Result<Arc<Serializer>, Thrown>> =
        LazyLock::new(|| create().map_err(|error| error.to_thrown()));
    SERIALIZER.as_ref().map_err(Clone::clone)
}

/// `serializer`: what the filters `serialize` and `normalize` of the
/// templates use.
pub fn component() -> Outcome<Component> {
    let serializer: Component = Arc::clone(serializer()?) as _;
    Ok(serializer)
}

/// `NormalizerInterface::normalize()` with groups.
pub fn normalize(value: &Value, groups: &[&str]) -> Outcome<Value> {
    let groups = PhpArray::list(groups.iter().map(|&group| group.into()));
    with_context(value, &php_array!["groups" => groups])
}

/// One member of an entity, `null` when the group does not have it.
pub fn member(value: &Value, group: &str, name: &str) -> Outcome<Value> {
    let context = php_array![
        "groups" => PhpArray::list([group.into()]),
        "attributes" => PhpArray::list([name.into()]),
    ];
    let members = with_context(value, &context)?;
    Ok(crate::support::arr::cast(&members)
        .get_bytes(name.as_bytes())
        .cloned()
        .unwrap_or_default())
}

fn with_context(value: &Value, context: &PhpArray) -> Outcome<Value> {
    serializer()?
        .normalize(value, None, context)
        .map_err(|error| error.to_thrown())
}

/// `contentToArray()`.
pub fn record(content: &Content, options: &Options) -> Outcome<Value> {
    let mut groups = vec!["get_content"];
    if options.with_definition {
        groups.push("get_definition");
    }
    if !options.locale.is_empty() {
        for field in content.raw_fields()? {
            if field.is_translatable()? {
                field.set_locale(Some(&options.locale))?;
            }
        }
    }
    // The serializer reads the extras again, in the locale of the request.
    let extras = presentation::extras(content)?;
    let mut result = crate::support::arr::cast(&normalize(&content.value(), &groups)?);
    result.insert("extras", extras.into());
    Ok(result.into())
}
