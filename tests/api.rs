//! The API, compared with the answers of PHP (`scripts/record/api.php`), and
//! the changes that Bolt itself can not make.

use std::sync::Arc;

use bolt::doctrine::Manager;
use bolt::kernel::{self, Application};
use bolt::support::arr;
use php2rs_compatibility_tools::php_array;
use php2rs_compatibility_tools::value::{PhpArray, Value, json, ops};
use php2rs_doctrine_dbal::ParameterTypes;
use php2rs_doctrine_orm::exception::from_dbal;
use php2rs_doctrine_orm::run_now::run_now;
use rstest::{fixture, rstest};
use symfony_http_foundation::request::{Create, Request};
use symfony_http_foundation::request_stack::RequestHandle;
use symfony_http_kernel::http_kernel::HttpKernelInterface;

use crate::reference::{manager, recorded, to_json};
use crate::templates::application;

/// The hash of the password `example`.
const PASSWORD: &str = "$2y$04$I1G/eXsHEWTh7kPEh62/tOKbnB7Mv1wDEdEtbY9iQ2ivg4CXOgFCK";
/// The headers that the recorder keeps.
const HEADERS: [&str; 6] = [
    "content-type",
    "allow",
    "link",
    "content-location",
    "etag",
    "www-authenticate",
];

/// A site, and a client that can change it.
struct Client {
    application: Application,
    manager: Arc<Manager>,
}

#[fixture]
fn client() -> Client {
    let manager = Arc::new(manager());
    let connection = manager.get_connection();
    let (password, user) = (
        php_array!["password" => PASSWORD],
        php_array!["username" => "admin"],
    );
    let types = ParameterTypes::new();
    let update = connection.update("bolt_user", &password, &user, &types);
    run_now(async { update.await.map_err(|error| from_dbal(&error)) }).unwrap();
    Client {
        application: application(),
        manager,
    }
}

impl Client {
    /// Sends a request of the recorder, and gives it with the answer.
    fn send(&self, sent: &PhpArray) -> PhpArray {
        let mut server = php_array!["HTTP_ACCEPT" => "*/*"];
        server.remove(&"HTTP_ACCEPT_LANGUAGE".into());
        for (name, value) in &arr::part(sent, "headers") {
            match &*arr::key_text(name) {
                "Accept" => server.insert("HTTP_ACCEPT", value.clone()),
                "Content-Type" => server.insert("CONTENT_TYPE", value.clone()),
                _ => {
                    server.insert("PHP_AUTH_USER", "admin".into());
                    server.insert("PHP_AUTH_PW", "example".into());
                }
            }
        }
        let request = Request::create_with(
            format!("http://localhost{}", arr::text_of(sent, "path")),
            Create {
                method: Some(arr::text_of(sent, "method").into()),
                server,
                content: arr::text_of(sent, "body").as_str().into(),
                ..Create::default()
            },
        );
        let kernel = self
            .application
            .kernel_with(Arc::clone(&self.manager))
            .unwrap();
        let request = RequestHandle::new(request.unwrap());
        let response = kernel
            .handle(&request, <dyn HttpKernelInterface>::MAIN_REQUEST, true)
            .unwrap();
        kernel::shut_down();
        // Each request of a server has its own entities.
        self.manager.clear().unwrap();
        response.with(|response| {
            let headers = HEADERS.iter().filter_map(|&name| {
                let value = response.headers().get(name, None)?;
                Some((name, Value::from(value)))
            });
            let mut answer = sent.clone();
            answer.insert("status", response.get_status_code().into());
            answer.insert("answer", sorted(&headers.collect()).into());
            let content = response
                .get_content()
                .map(|content| content.as_bytes().to_vec());
            let content = content.unwrap_or_default();
            answer.insert(
                "content",
                without_tokens(&String::from_utf8(content).unwrap()).into(),
            );
            answer
        })
    }

    /// Sends a document and gives the status and the answer.
    fn change(&self, path: &str, document: &str) -> (i64, PhpArray) {
        let answer = self.send(&php_array![
            "method" => "PUT",
            "path" => path,
            "headers" => php_array!["Authorization" => "", "Content-Type" => "application/json"],
            "body" => document,
        ]);
        let status = answer.get_bytes(b"status").map_or(0, ops::to_int);
        (status, document_of(&answer))
    }

    /// The stored members of a thing.
    fn read(&self, path: &str) -> PhpArray {
        let request = php_array!["method" => "GET", "path" => path];
        let mut document = document_of(&self.send(&request));
        document.remove(&"extras".into());
        document.remove(&"modifiedAt".into());
        document
    }
}

/// The text without the values of the tokens, which are different each time.
fn without_tokens(content: &str) -> String {
    let mut parts = content.split("token=");
    let first = parts.next().unwrap_or_default().to_owned();
    parts.fold(first, |text, part| {
        let end = part.find(['"', '\\']).unwrap_or(part.len());
        format!("{text}token={}", &part[end..])
    })
}

fn document_of(answer: &PhpArray) -> PhpArray {
    let content = arr::text_of(answer, "content");
    arr::cast(&json::decode_assoc(content.as_bytes(), 512, false).unwrap())
}

/// The headers in the order of their names.
fn sorted(headers: &PhpArray) -> PhpArray {
    let mut headers: Vec<_> = headers
        .iter()
        .map(|(name, value)| (arr::key_text(name), value.clone()))
        .collect();
    headers.sort_by(|(one, _), (other, _)| one.cmp(other));
    headers.into_iter().collect()
}

#[rstest]
#[case::json("json of ")]
#[case::json_ld("jsonld of ")]
#[case::json_api("jsonapi of ")]
#[case::include("include")]
#[case::words("words of a record")]
#[case::resources("names of the resources")]
#[case::accept("Accept: ")]
#[case::delete("DELETE ")]
#[case::put("PUT ")]
#[case::graphql("GraphQL ")]
fn the_answers_are_the_same_as_in_php(#[case] group: &str) {
    let recorded = recorded("api/requests");
    let mut cases = recorded
        .iter()
        .filter(|(name, _)| arr::key_text(name).starts_with(group));

    let different = cases.find_map(|(_, requests)| {
        let client = client();
        let mut requests = arr::cast(requests)
            .values()
            .map(arr::cast)
            .collect::<Vec<_>>();
        for request in &mut requests {
            let headers = sorted(&arr::part(request, "answer"));
            request.insert("answer", headers.into());
        }
        let pairs = requests
            .into_iter()
            .map(|request| (client.send(&request), request));
        pairs
            .into_iter()
            .find(|(answer, request)| to_json(answer.clone()) != to_json(request.clone()))
    });

    let (answer, request) = different.unwrap_or_default();
    assert_eq!(to_json(answer), to_json(request));
}

#[rstest]
#[case::date(
    "contents/2",
    r#"{"createdAt":"2020-01-02T03:04:05+01:00"}"#,
    "createdAt",
    r#""2020-01-02T02:04:05+00:00""#
)]
#[case::no_date("contents/2", r#"{"depublishedAt":null}"#, "depublishedAt", "null")]
#[case::text("fields/30", r#"{"value":"new"}"#, "value", r#""new""#)]
#[case::list("fields/30", r#"{"value":["new"]}"#, "value", r#""new""#)]
fn a_change_keeps_the_other_members(
    client: Client,
    #[case] path: &str,
    #[case] document: &str,
    #[case] member: &str,
    #[case] expected: &str,
) {
    let mut expected_document = client.read(&format!("/api/{path}"));
    let expected = json::decode_assoc(expected.as_bytes(), 512, false).unwrap();
    expected_document.insert(member, expected);

    client.change(&format!("/api/{path}"), document);

    let changed = client.read(&format!("/api/{path}"));
    assert_eq!(to_json(changed), to_json(expected_document));
}

#[rstest]
#[case::unknown_field(r#"{"fields":[{"name":"nothing","value":"x"}]}"#)]
#[case::field_without_a_name(r#"{"fields":[{"value":"x"}]}"#)]
#[case::unknown_content_type(r#"{"contentType":"nothing"}"#)]
#[case::wrong_part_after_a_good_one(r#"{"status":"draft","fields":[5]}"#)]
fn a_refused_change_changes_nothing(client: Client, #[case] document: &str) {
    let before = client.read("/api/contents/2");

    let (status, _) = client.change("/api/contents/2", document);

    let after = client.read("/api/contents/2");
    assert_eq!((status, to_json(after)), (400, to_json(before)));
}

#[rstest]
fn a_draft_is_hidden_from_visitors(client: Client) {
    let (status, _) = client.change("/api/contents/2", r#"{"status":"draft"}"#);

    let request = php_array!["method" => "GET", "path" => "/api/contents/2"];
    let answer = client.send(&request);
    let hidden = answer.get_bytes(b"status").map_or(0, ops::to_int);
    assert_eq!((status, hidden), (200, 404));
}

#[rstest]
#[case::content(
    r#"mutation{update_contentContent(input:{id:"/api/contents/2",contentType:"pages",status:"published",createdAt:"2020-01-02T03:04:05+01:00"}){content{id}}}"#,
    "/api/contents/2",
    "createdAt",
    "2020-01-02T02:04:05+00:00"
)]
#[case::field(
    r#"mutation{update_fieldField(input:{id:"/api/fields/30",name:"slug",content:{id:"/api/contents/2",contentType:"pages",status:"published",createdAt:"2020-01-02"},value:"new"}){field{id}}}"#,
    "/api/fields/30",
    "value",
    "new"
)]
fn a_mutation_changes_a_member(
    client: Client,
    #[case] mutation: &str,
    #[case] path: &str,
    #[case] member: &str,
    #[case] expected: &str,
) {
    let mutation = json::encode(&php_array!["query" => mutation].into(), 0, 512).unwrap();

    let answer = client.send(&php_array![
        "method" => "POST",
        "path" => "/api/graphql",
        "headers" => php_array!["Authorization" => "", "Content-Type" => "application/json"],
        "body" => mutation.json.unwrap_or_default(),
    ]);

    let changed = arr::text_of(&client.read(path), member);
    assert_eq!(changed, expected, "{}", arr::text_of(&answer, "content"));
}
