//! What each user may do and sees in the menu of the control panel, compared
//! with PHP (`scripts/record/permissions.php`).

use std::sync::Arc;

use bolt::configuration::content::content_type;
use bolt::entity::{Entity, Outcome};
use bolt::security::{entity_user, user_agent};
use bolt::services::Services;
use bolt::support::arr;
use bolt::support::collection::{CONTENT_TYPE, Collection};
use bolt::{backend_menu, repository, site};
use php2rs_compatibility_tools::php_array;
use php2rs_compatibility_tools::value::{PhpArray, Value};
use rstest::rstest;
use symfony_http_foundation::request::Request;
use symfony_http_foundation::request_stack::RequestHandle;
use symfony_security_core::authentication::token::UsernamePasswordToken;
use symfony_security_core::authentication::token::storage::TokenStorageInterface;

use crate::reference::{recorded, to_json};
use crate::templates::kernel;

fn input(name: &str) -> PhpArray {
    arr::cast(arr::isset(&recorded("permissions/input"), name).unwrap())
}

/// The names of `attributes` that the user has for a subject.
fn granted(services: &Services, attributes: &PhpArray, subject: &Value) -> Outcome<Value> {
    let mut granted = PhpArray::new();
    for attribute in attributes.values() {
        if services.is_granted(&arr::text(attribute), subject)? {
            granted.push(attribute.clone()).unwrap();
        }
    }
    Ok(granted.into())
}

fn sign_in(services: &Services, name: &str) {
    let user = repository::user::by_username(services.manager(), name);
    let user = user.unwrap().unwrap();
    let roles = user.roles().unwrap();
    let token = UsernamePasswordToken::new(entity_user(&user), "main", roles).unwrap();
    let tokens = services.tokens();
    tokens.set_token(Some(Arc::new(token))).unwrap();
}

fn describe(name: &str) -> Outcome<PhpArray> {
    let site = site::current()?;
    let services = site.services()?;
    sign_in(&services, name);
    let content = input("content");
    let (mut types, mut records) = (PhpArray::new(), PhpArray::new());
    for name in input("types").values().map(arr::text) {
        let definition = content_type(&name, &site.section("contenttypes"));
        let subject = Collection::value(CONTENT_TYPE, definition);
        types.insert(name.as_str(), granted(&services, &content, &subject)?);
    }
    for id in input("records").values() {
        let id = arr::text(id);
        let record = repository::content::by_id(services.manager(), id.parse().unwrap())?;
        let subject = record.unwrap().value();
        records.insert(
            format!("record {id}").as_str(),
            granted(&services, &content, &subject)?,
        );
    }
    Ok(php_array![
        "global" => granted(&services, &input("global"), &Value::Null)?,
        "types" => types,
        "records" => records,
        "menu" => backend_menu::build()?,
    ])
}

#[rstest]
#[case::developer("admin")]
#[case::administrator("tom_admin")]
#[case::chief_editor("jane_chief")]
#[case::editor("john_editor")]
#[case::editor_with_other_roles("steve")]
#[case::user("eddie")]
fn each_user_has_the_permissions_and_the_menu_of_php(#[case] name: &str) {
    let mut request = Request::create("http://localhost:8000/bolt/").unwrap();
    let attributes = request.attributes_mut();
    attributes.set("_route", "bolt_dashboard".into());
    attributes.set("_route_params", PhpArray::new().into());

    let kernel = kernel();
    let found = kernel.with_templates(&RequestHandle::new(request), |_| describe(name));

    let expected = recorded(&format!("permissions/{name}"));
    assert_eq!(to_json(found.unwrap().unwrap().unwrap()), to_json(expected));
}

#[rstest]
fn browsers_have_the_names_of_php() {
    let names =
        input("browsers")
            .values()
            .map(arr::text)
            .fold(PhpArray::new(), |mut names, header| {
                let name = user_agent::describe(&header);
                names.insert(header.as_str(), name.into());
                names
            });

    assert_eq!(to_json(names), to_json(recorded("permissions/browsers")));
}
