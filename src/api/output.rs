//! The text of the things of the API in its three formats.

use php2rs_compatibility_tools::php_array;
use php2rs_compatibility_tools::value::{PhpArray, Value};
use symfony_http_foundation::request_stack::RequestHandle;

use crate::api::format::{Format, JSON_API, JSON_LD};
use crate::api::links::{Address, Pages};
use crate::api::{PREFIX, Resource};
use crate::entity::{Content, Entity, Field, Outcome, Relation};
use crate::repository::Pager;
use crate::serialiser;
use crate::support::arr;

/// The address of an entity.
pub(super) fn address(resource: Resource, entity: &Value) -> Outcome<String> {
    let id = match resource {
        Resource::Contents => read_id::<Content>(entity)?,
        Resource::Fields => read_id::<Field>(entity)?,
        Resource::Relations => read_id::<Relation>(entity)?,
    };
    Ok(resource.address(&id))
}

fn read_id<T: Entity>(entity: &Value) -> Outcome<String> {
    let id = T::of_value(entity).map(|entity| entity.read("id"));
    Ok(id.transpose()?.as_ref().map_or_default(arr::text))
}

/// The two records of a relation, by the names of the members.
fn ends(entity: &Value) -> Outcome<Vec<(&'static str, String)>> {
    let mut ends = Vec::new();
    for name in ["fromContent", "toContent"] {
        let relation = Relation::of_value(entity);
        let content = relation.map(|relation| relation.read(name)).transpose()?;
        let content = content.unwrap_or(Value::Null);
        ends.push((name, address(Resource::Contents, &content)?));
    }
    Ok(ends)
}

/// The members of an entity. PHP gives an empty list for a field that is a
/// collection or a set, because its class is a list for the serializer.
pub(super) fn members(resource: Resource, entity: &Value) -> Outcome<PhpArray> {
    if resource == Resource::Relations {
        let ends = ends(entity)?.into_iter();
        return Ok(ends
            .map(|(name, address)| (name, Value::from(address)))
            .collect());
    }
    if let Some(field) = Field::of_value(entity) {
        return Ok(php_array![
            "name" => field.name()?,
            "definition" => serialiser::normalize(&field.definition()?.into(), &[resource.group()])?,
            "value" => serialiser::normalize(&field.api_value()?, &[resource.group()])?,
            "type" => field.kind().name(),
        ]);
    }
    let members = serialiser::normalize(entity, &[resource.group()])?;
    Ok(arr::cast(&members))
}

/// The start of a document in JSON-LD.
fn linked(resource: Resource, address: &str, kind: &str) -> PhpArray {
    php_array![
        "@context" => format!("{PREFIX}/contexts/{}", resource.name()),
        "@id" => address,
        "@type" => kind,
    ]
}

/// The names that a member cannot have in JSON:API.
fn plain_name(name: &str) -> String {
    let is_reserved = matches!(name, "id" | "type" | "links" | "relationships" | "included");
    if is_reserved {
        format!("_{name}")
    } else {
        name.to_owned()
    }
}

fn reference(address: &str) -> PhpArray {
    php_array!["id" => address, "type" => Resource::Contents.name()]
}

/// `data` of an entity in JSON:API.
fn data(resource: Resource, entity: &Value) -> Outcome<PhpArray> {
    let mut data = php_array![
        "id" => address(resource, entity)?,
        "type" => resource.name(),
    ];
    if resource == Resource::Relations {
        let mut relationships = PhpArray::new();
        for (name, address) in ends(entity)? {
            let end = php_array!["type" => Resource::Contents.name(), "id" => address];
            relationships.insert(name, php_array!["data" => end].into());
        }
        data.insert("relationships", relationships.into());
        return Ok(data);
    }
    let mut attributes = PhpArray::new();
    for (name, value) in &members(resource, entity)? {
        attributes.insert(plain_name(&arr::key_text(name)), value.clone());
    }
    data.insert("attributes", attributes.into());
    Ok(data)
}

/// The things that `include=` names, each one time.
fn included(entities: &[Value], names: &[String]) -> Outcome<PhpArray> {
    let mut addresses: Vec<String> = Vec::new();
    for entity in entities {
        for (name, address) in ends(entity)? {
            if names.iter().any(|wanted| wanted == name) && !addresses.contains(&address) {
                addresses.push(address);
            }
        }
    }
    let included = addresses.iter().map(|address| reference(address).into());
    Ok(PhpArray::list(included))
}

/// Adds what a request in JSON:API wants with the things.
fn include(
    document: &mut PhpArray,
    request: &RequestHandle,
    resource: Resource,
    entities: &[Value],
) -> Outcome<()> {
    let names = request.with(|request| {
        let names = arr::isset(request.query().all(), "include").map(arr::text);
        names.unwrap_or_default()
    });
    let names: Vec<String> = names.split(',').map(str::to_owned).collect();
    if resource == Resource::Relations {
        let included = included(entities, &names)?;
        if !included.is_empty() {
            document.insert("included", included.into());
        }
    }
    Ok(())
}

/// The document for one thing.
pub fn item(
    request: &RequestHandle,
    format: Format,
    resource: Resource,
    entity: &Value,
) -> Outcome<PhpArray> {
    if format == JSON_LD {
        let mut document = linked(resource, &address(resource, entity)?, resource.name());
        for (name, value) in &members(resource, entity)? {
            document.insert(name.clone(), value.clone());
        }
        Ok(document)
    } else if format == JSON_API {
        let mut document = php_array!["data" => data(resource, entity)?];
        include(
            &mut document,
            request,
            resource,
            std::slice::from_ref(entity),
        )?;
        Ok(document)
    } else {
        members(resource, entity)
    }
}

/// `hydra:search`: the parameters that make a list smaller.
fn search(resource: Resource, path: &str) -> PhpArray {
    let mapping = resource.filters().iter().map(|&variable| {
        let property = variable.trim_end_matches("[]");
        php_array![
            "@type" => "IriTemplateMapping",
            "variable" => variable,
            "property" => property,
            "required" => false,
        ]
        .into()
    });
    php_array![
        "@type" => "hydra:IriTemplate",
        "hydra:template" => format!("{path}{{?{}}}", resource.filters().join(",")),
        "hydra:variableRepresentation" => "BasicRepresentation",
        "hydra:mapping" => PhpArray::list(mapping),
    ]
}

/// `PartialCollectionViewNormalizer`.
fn view(address: &Address, pages: &Pages) -> PhpArray {
    let mut view = php_array![
        "@id" => address.page(pages.this()),
        "@type" => "hydra:PartialCollectionView",
    ];
    if pages.is_paginated() {
        view.insert("hydra:first", address.page(Some(1)).into());
        view.insert("hydra:last", address.page(Some(pages.last)).into());
        if let Some(previous) = pages.previous() {
            view.insert("hydra:previous", address.page(Some(previous)).into());
        }
        if pages.current < pages.last {
            view.insert("hydra:next", address.page(Some(pages.current + 1)).into());
        }
    }
    view
}

/// The list as a document of Hydra. `list` is its address.
fn hydra(
    request: &RequestHandle,
    resource: Resource,
    pager: &Pager,
    list: &str,
) -> Outcome<PhpArray> {
    let mut found = Vec::new();
    for entity in pager.items().values() {
        let mut member = php_array![
            "@id" => address(resource, entity)?,
            "@type" => resource.name(),
        ];
        for (name, value) in &members(resource, entity)? {
            member.insert(name.clone(), value.clone());
        }
        found.push(member.into());
    }
    let mut document = linked(resource, list, "hydra:Collection");
    document.insert("hydra:totalItems", pager.total().into());
    document.insert("hydra:member", PhpArray::list(found).into());
    let address = Address::of_request(request);
    let numbers = pages(pager);
    if numbers.is_paginated() || address.has_filters() {
        document.insert("hydra:view", view(&address, &numbers).into());
    }
    document.insert("hydra:search", search(resource, address.path()).into());
    Ok(document)
}

fn pages(pager: &Pager) -> Pages {
    Pages {
        current: pager.page(),
        last: pager.pages(),
    }
}

/// The list as a document of JSON:API.
fn json_api(request: &RequestHandle, resource: Resource, pager: &Pager) -> Outcome<PhpArray> {
    let address = Address::of_request(request);
    let numbers = pages(pager);
    let mut links = php_array!["self" => address.page(numbers.this())];
    if numbers.is_paginated() {
        links.insert("first", address.page(Some(1)).into());
        links.insert("last", address.page(Some(numbers.last)).into());
        if let Some(previous) = numbers.previous() {
            links.insert("prev", address.page(Some(previous)).into());
        }
        if numbers.current != numbers.last {
            links.insert("next", address.page(Some(numbers.current + 1)).into());
        }
    }
    let entities: Vec<Value> = pager.items().values().cloned().collect();
    let mut found = Vec::new();
    for entity in &entities {
        found.push(data(resource, entity)?.into());
    }
    let mut document = php_array![
        "links" => links,
        "meta" => php_array![
            "totalItems" => pager.total(),
            "itemsPerPage" => pager.per_page(),
            "currentPage" => pager.page(),
        ],
        "data" => PhpArray::list(found),
    ];
    include(&mut document, request, resource, &entities)?;
    Ok(document)
}

/// The document for a page of a list. `list` is the address of the list.
pub fn collection(
    request: &RequestHandle,
    format: Format,
    resource: Resource,
    pager: &Pager,
    list: &str,
) -> Outcome<PhpArray> {
    if format == JSON_LD {
        hydra(request, resource, pager, list)
    } else if format == JSON_API {
        json_api(request, resource, pager)
    } else {
        let mut found = Vec::new();
        for entity in pager.items().values() {
            found.push(members(resource, entity)?.into());
        }
        Ok(PhpArray::list(found))
    }
}
