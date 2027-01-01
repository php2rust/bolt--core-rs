//! A site with code of its own: each part of `bolt::extension::Code`.

use std::sync::Arc;

use bolt::controller::{Arguments, Page, action, class, response};
use bolt::entity::declaration::{EntityClass, Type, text};
use bolt::entity::field::Field;
use bolt::entity::field::kind::{self, FieldKind};
use bolt::entity::{Entity, Outcome, accessors, on};
use bolt::events::listen;
use bolt::extension::Code;
use bolt::kernel::{Application, Settings};
use bolt::services::Services;
use bolt::{console, doctrine};
use php2rs_compatibility_tools::value::{PhpArray, Value};
use php2rs_doctrine_orm::exception::from_dbal;
use php2rs_doctrine_orm::object::construct;
use php2rs_doctrine_orm::run_now::run_now;
use rstest::{fixture, rstest};
use symfony_console::command::command::{Code as CommandCode, Command};
use symfony_console::exception::Result as ConsoleResult;
use symfony_console::tester::command_tester::{CommandTester, ExecuteOptions};
use symfony_event_dispatcher::EventDispatcher;
use symfony_http_kernel::controller::Parameter;
use symfony_http_kernel::controller_resolver::{ClassRegistry, DeclarationError};
use symfony_http_kernel::event::ResponseEvent;
use symfony_http_kernel::http_kernel::KernelEvents;

use crate::pages::{get, settings};

const ROUTES: &str = include_str!("data/routes.yaml");
const LAST_ROUTES: &str = include_str!("data/last_routes.yaml");

bolt::entity! {
    /// A note of a visitor.
    Note, "App\\Entity\\Note"
}

fn entities() -> Vec<String> {
    EntityClass::new(Note::CLASS)
        .id(Value::Null)
        .column("text", Type::Of("string"), "".into(), text(100))
        .register();
    accessors::<Note>(&["text"]);
    on::<Note>("getId", |this, _| this.read("id"));
    vec![Note::CLASS.to_owned()]
}

/// A type of field that always shows stars.
struct Stars;

impl FieldKind for Stars {
    fn class(&self) -> &'static str {
        "App\\Entity\\Field\\StarsField"
    }

    fn name(&self) -> &'static str {
        "stars"
    }

    fn twig_value(&self, field: &Field) -> Outcome<Value> {
        let count = field.text()?.len();
        Ok("*".repeat(count).into())
    }
}

fn controllers(classes: &mut ClassRegistry) -> Result<(), DeclarationError> {
    let hello = |arguments: &Arguments<'_>| -> Page {
        response(format!("Hello {}", arguments.text(1)).into_bytes(), 200)
    };
    let name = vec![Parameter::new("name")];
    let methods = vec![action("hello", name, hello)];
    classes.declare_class(class("App\\Controller\\HelloController", None, methods))
}

fn listeners(dispatcher: &EventDispatcher, _: &Arc<Services>) -> Outcome<()> {
    listen(
        dispatcher,
        KernelEvents::RESPONSE,
        0,
        |event: &mut ResponseEvent| {
            event.get_response().with_mut(|response| {
                let set = response.headers_mut().set(b"X-Own", "yes", true);
                set.map_err(|error| Arc::new(error) as _)
            })
        },
    )
}

fn commands(site: &Application) -> ConsoleResult<Vec<Command>> {
    let folder = site.project_folder().ends_with("tests/sites/core");
    let code = CommandCode::Closure(Arc::new(move |_, output| {
        output.writeln(&format!("The core site: {folder}"))?;
        Ok(0)
    }));
    let mut command = Command::new(Some("app:where"), None)?;
    command.set_code(code);
    Ok(vec![command])
}

#[fixture]
fn site() -> Application {
    let code = Code {
        routes: ROUTES,
        last_routes: LAST_ROUTES,
        controllers: Some(controllers),
        listeners: Some(listeners),
        commands: Some(commands),
        entities: Some(entities),
        fields: Some(|| vec![Arc::new(Stars)]),
        ..Code::default()
    };
    Application::new(Settings { code, ..settings() }).unwrap()
}

#[rstest]
#[case::before_the_pages_of_bolt("/page/hello", "Hello first")]
#[case::with_a_parameter("/hello/world", "Hello world")]
#[case::after_the_pages_of_bolt("/some-page", "Hello some-page")]
fn a_route_of_the_site_finds_its_controller(
    site: Application,
    #[case] path: &str,
    #[case] page: &str,
) {
    assert_eq!(get(&site, path).0, page);
}

#[rstest]
fn a_listener_of_the_site_changes_the_answer(site: Application) {
    assert_eq!(get(&site, "/hello/world").1.as_deref(), Some("yes"));
}

#[rstest]
fn a_command_of_the_site_runs(site: Application) {
    let command = console::application(&site).unwrap().find("app:where");
    let mut tester = CommandTester::new(command.unwrap());

    tester
        .execute(PhpArray::new(), ExecuteOptions::default())
        .unwrap();

    assert_eq!(tester.get_display(false).unwrap(), "The core site: true\n");
}

#[rstest]
fn an_entity_of_the_site_is_stored(site: Application) {
    let manager = site.manager().unwrap();
    let connection = manager.get_connection();
    let run = |sql: &str| {
        let (none, types) = Default::default();
        run_now(async {
            connection
                .execute_statement(sql, &none, &types)
                .await
                .map_err(|error| from_dbal(&error))
        })
        .unwrap();
    };
    doctrine::schema(&manager)
        .unwrap()
        .iter()
        .for_each(|sql| run(sql));
    let note = Note::from_object(construct(Note::CLASS, &[]).unwrap());
    note.write("text", "Hello").unwrap();

    manager.persist(note.object()).unwrap();
    run_now(manager.flush()).unwrap();

    let (none, types) = Default::default();
    let text = run_now(async {
        connection
            .fetch_one("SELECT text FROM bolt_note", &none, &types)
            .await
            .map_err(|error| from_dbal(&error))
    });
    assert_eq!(text.unwrap(), Some(Value::from("Hello")));
}

#[rstest]
fn a_type_of_field_of_the_site_is_known(site: Application) {
    drop(site);
    assert_eq!(kind::of_name("stars").class(), Stars.class());
}
