//! The functions, filters and tests of Bolt in templates: the blocks of
//! `tests/templates`, compared with those that PHP renders
//! (`scripts/record/templates.php`).

use std::sync::Arc;

use bolt::entity::{Entity, Field};
use bolt::extension::Code;
use bolt::kernel::{Application, Settings};
use bolt::locale::local_date;
use bolt::rich_text::RichText;
use bolt::site;
use php2rs_compatibility_tools::value::{PhpArray, PhpString, Value};
use rstest::rstest;
use symfony_http_foundation::request::Request;
use symfony_http_foundation::request_stack::RequestHandle;
use twig::Environment;

use crate::configuration::options;
use crate::reference::{manager, recorded, to_json};

#[allow(
    clippy::all,
    clippy::pedantic,
    clippy::nursery,
    clippy::disallowed_types,
    unused,
    reason = "generated code"
)]
mod compiled {
    include!(concat!(env!("OUT_DIR"), "/test_templates.rs"));
}

/// The program of the reference site.
pub fn application() -> Application {
    let application = Application::new(Settings {
        options: options("project"),
        theme: compiled::TEMPLATES,
        table_prefix: "bolt_".to_owned(),
        backend_url: "/bolt".to_owned(),
        remember_lifetime: 2_592_000,
        extensions: [RichText::Article, RichText::Redactor]
            .map(RichText::extension)
            .to_vec(),
        code: Code::default(),
    });
    application.unwrap()
}

/// The kernel of the reference site, with a database of its own.
pub fn kernel() -> Arc<bolt::kernel::Kernel> {
    application().kernel_with(Arc::new(manager())).unwrap()
}

/// The request for the page of a record.
pub fn request() -> RequestHandle {
    let mut request = Request::create("http://localhost:8000/entry/29").unwrap();
    let parameters = [("contentTypeSlug", "entry"), ("slugOrId", "29")];
    let attributes = request.attributes_mut();
    attributes.set("_route", "record".into());
    for (name, value) in parameters {
        attributes.set(name, value.into());
    }
    let parameters = parameters.map(|(name, value)| (name, Value::from(value)));
    let parameters = PhpArray::from_iter(parameters);
    attributes.set("_route_params", parameters.into());
    RequestHandle::new(request)
}

/// How the program has a template.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Engine {
    /// The build compiled it.
    Compiled,
    /// The program reads it when it runs, as the content of a field.
    Interpreted,
}

/// The text of each block, or the message of its error. PHP prints a
/// notification at its place, the port before the page.
fn render_blocks(environment: &Environment, name: &str) -> PhpArray {
    let template = environment.load(name.as_bytes()).unwrap();
    let mut blocks = PhpArray::new();
    for block in template.block_names(environment, PhpArray::new()).unwrap() {
        let result = match template.render_block(environment, &block, PhpArray::new()) {
            Ok(text) => {
                let services = site::current().unwrap().services().unwrap();
                let text = [&services.take_printed(), text.trim_ascii()].concat();
                PhpString::from(text.trim_ascii()).into()
            }
            Err(error) => {
                let error = error.previous().unwrap_or(&error);
                let message = String::from_utf8_lossy(error.raw_message()).into_owned();
                PhpArray::from_iter([("error", Value::from(message))]).into()
            }
        };
        blocks.insert(String::from_utf8(block).unwrap().as_str(), result);
    }
    blocks
}

#[rstest]
#[case::collections("collections")]
#[case::fields("fields")]
#[case::images("images")]
#[case::jasny("jasny")]
#[case::lists("lists")]
#[case::loops("loops")]
#[case::objects("objects")]
#[case::pages("pages")]
#[case::records("records")]
#[case::related("related")]
#[case::symfony("symfony")]
#[case::text("text")]
fn blocks_are_the_same_as_in_php(
    #[case] name: &str,
    #[values(Engine::Compiled, Engine::Interpreted)] engine: Engine,
) {
    let kernel = kernel();
    let file = format!("tests/{name}.twig");

    let blocks = kernel.with_templates(&request(), |environment| {
        environment.interpret_templates(engine == Engine::Interpreted);
        render_blocks(environment, &file)
    });

    let recorded = recorded(&format!("templates/{name}"));
    assert_eq!(to_json(blocks.unwrap().unwrap()), to_json(recorded));
}

/// Carbon refuses the field, so PHP answers with an error. The port reads the
/// text of the field.
#[rstest]
fn a_date_field_is_shown_as_a_local_date() {
    let kernel = kernel();
    let definition = PhpArray::from_iter([("type", Value::from("date"))]);

    let text = kernel.with_templates(&request(), |_| {
        let field = Field::from_definition(&definition, "date", "Date").unwrap();
        field.set_value("1974-10-11T11:12:00+00:00".into()).unwrap();
        local_date(&field.value(), Some("F j, Y H:i"), Some("en"), None).unwrap()
    });

    assert_eq!(text.unwrap().unwrap(), "October 11, 1974 11:12");
}
