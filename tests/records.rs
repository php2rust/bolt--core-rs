//! The entities and the repositories, compared with what PHP gives for the
//! same database (`scripts/record/records.php`).

use bolt::doctrine;
use bolt::entity::{Content, Entity, Media, Outcome};
use bolt::repository::content::{self, Neighbour, Page};
use bolt::repository::relation::{self, Direction, Visibility};
use bolt::repository::{Pager, field, media, user};
use bolt::support::arr;
use php2rs_compatibility_tools::date::object::date_of;
use php2rs_compatibility_tools::value::{PhpArray, Value};
use php2rs_doctrine_orm::run_now::run_now;
use rstest::{fixture, rstest};

use crate::reference::{Reference, recorded, to_json};

#[fixture]
fn reference() -> Reference {
    Reference::new("en")
}

#[rstest]
fn the_tables_are_the_same(reference: Reference) {
    let mut expected: Vec<String> = recorded("records/schema").values().map(arr::text).collect();
    expected.sort();

    let mut schema = doctrine::schema(&reference.manager).unwrap();
    schema.sort();

    assert_eq!(schema, expected);
}

fn record(content: &Content) -> Outcome<PhpArray> {
    let mut fields = PhpArray::new();
    for field in content.fields()? {
        let recorded = PhpArray::from_iter([
            ("type", field.kind().name().into()),
            ("locale", field.current_locale()?.into()),
            ("label", field.setting("label")?),
            ("text", field.text()?.into()),
            ("value", field.api_value()?),
        ]);
        fields.insert(field.name()?, recorded.into());
    }
    let mut taxonomies = Vec::new();
    for taxonomy in content.taxonomies(None)? {
        let name = format!("{}/{}", taxonomy.taxonomy_slug()?, taxonomy.slug()?);
        taxonomies.push(Value::from(name));
    }
    let author = content.author()?.map(|author| author.display_name());
    let published = date_of(&content.date("publishedAt")?).map(|date| date.format("c"));
    Ok(PhpArray::from_iter([
        ("text", content.text()?.into()),
        ("type", content.content_type_slug()?.into()),
        ("singular", content.content_type_singular_name()?.into()),
        ("status", content.status()?.into()),
        ("slug", content.slug(None)?.map_or(Value::Null, Value::from)),
        (
            "author",
            author.transpose()?.map_or(Value::Null, Value::from),
        ),
        ("published", published.map_or(Value::Null, Value::from)),
        ("fields", fields.into()),
        ("taxonomies", PhpArray::list(taxonomies).into()),
    ]))
}

#[rstest]
#[case::english("en")]
#[case::dutch("nl")]
fn the_records_are_the_same(#[case] locale: &str) {
    let expected = recorded(&format!("records/records-{locale}"));
    let reference = Reference::new(locale);

    let mut records = PhpArray::new();
    for id in expected.keys() {
        let content =
            content::by_id(&reference.manager, arr::key_text(id).parse().unwrap()).unwrap();
        records.insert(id.clone(), record(&content.unwrap()).unwrap().into());
    }

    assert_eq!(to_json(records), to_json(expected));
}

fn id<T: Entity>(entity: &T) -> Value {
    entity.read("id").unwrap()
}

fn one<T: Entity>(found: Outcome<Option<T>>) -> Value {
    found.unwrap().as_ref().map_or(Value::Null, id)
}

fn ids<T: Entity>(found: Outcome<Vec<T>>) -> Value {
    PhpArray::list(found.unwrap().iter().map(id)).into()
}

fn page(found: Outcome<Pager>) -> Value {
    let found = found.unwrap();
    PhpArray::from_iter([
        ("total", found.total().into()),
        ("pages", found.pages().into()),
        ("items", ids(Ok(found.entities::<Content>()))),
    ])
    .into()
}

/// The same input as the recorder has.
struct Input {
    reference: Reference,
    names: PhpArray,
}

impl Input {
    fn content(&self, name: &str) -> Content {
        let id = self.text(name).parse().unwrap();
        content::by_id(&self.reference.manager, id)
            .unwrap()
            .unwrap()
    }

    fn text(&self, name: &str) -> String {
        arr::text_of(&self.names, name)
    }

    fn by_category(&self, visibility: Visibility) -> Value {
        let taxonomy = PhpArray::from_iter([("slug", "categories".into())]);
        let page_ = Page { number: 1, size: 4 };
        let slug = self.text("category");
        page(content::for_taxonomy(
            &self.reference.manager,
            page_,
            &taxonomy,
            &slug,
            visibility,
        ))
    }

    fn search(&self, term: &str, visibility: Visibility) -> Value {
        let types = ["entries".to_owned(), "pages".to_owned()];
        let all = Page {
            number: 1,
            size: 200,
        };
        page(content::search(
            &self.reference.manager,
            term,
            all,
            &types,
            visibility,
        ))
    }

    fn by_slug(&self, content_type: Option<&str>) -> Value {
        let slug = self.text("slug");
        one(content::by_slug(
            &self.reference.manager,
            &slug,
            content_type,
        ))
    }

    fn beside(&self, column: &str, neighbour: Neighbour, content_type: Option<&str>) -> Value {
        let value = self.content("middle").read(column).unwrap();
        one(content::adjacent(
            &self.reference.manager,
            column,
            neighbour,
            value,
            content_type,
        ))
    }

    fn relations(&self, name: &str, visibility: Visibility, direction: Direction) -> Value {
        let content = self.content(name);
        ids(relation::of_content(
            &self.reference.manager,
            &content,
            None,
            None,
            visibility,
            direction,
        ))
    }
}

#[fixture]
fn input(reference: Reference) -> Input {
    Input {
        reference,
        names: recorded("records/input"),
    }
}

fn latest(input: &Input) -> Value {
    let types = ["entries".to_owned(), "pages".to_owned()];
    let second = Page { number: 2, size: 5 };
    page(content::latest(&input.reference.manager, &types, second))
}

fn named_relations(input: &Input) -> Value {
    let name = input.content("to").content_type_slug().unwrap();
    ids(relation::of_content(
        &input.reference.manager,
        &input.content("from"),
        Some(&name),
        Some(1),
        Visibility::Published,
        Direction::Both,
    ))
}

fn first_relation(input: &Input) -> Value {
    one(relation::first_of_content(
        &input.reference.manager,
        &input.content("to"),
        None,
        Visibility::Published,
    ))
}

fn by_field_value(input: &Input) -> Value {
    let slug = input.text("slug");
    one(content::by_field_value(
        &input.reference.manager,
        "slug",
        &slug,
        None,
    ))
}

fn relation_between(input: &Input) -> Value {
    let (from, to) = (input.content("to"), input.content("from"));
    one(relation::between(&input.reference.manager, &from, &to))
}

fn media_file(input: &Input) -> Value {
    let found: Outcome<Option<Media>> =
        media::by_filename(&input.reference.manager, &input.text("file"), "files");
    one(found)
}

#[rstest]
#[case::for_taxonomy("for_taxonomy", |input: &Input| input.by_category(Visibility::Published))]
#[case::for_taxonomy_all("for_taxonomy_all", |input: &Input| input.by_category(Visibility::All))]
#[case::latest("latest", latest)]
#[case::search("search", |input: &Input| input.search("Lorem ipsum", Visibility::Published))]
#[case::search_all("search_all", |input: &Input| input.search("Lorem ipsum", Visibility::All))]
#[case::search_quote("search_quote", |input: &Input| input.search("\"é", Visibility::Published))]
#[case::by_id("by_id", |input: &Input| one(content::by_id(&input.reference.manager, 3)))]
#[case::by_slug("by_slug", |input: &Input| input.by_slug(None))]
#[case::by_slug_in_type("by_slug_in_type", |input: &Input| input.by_slug(Some("entries")))]
#[case::by_slug_in_other("by_slug_in_other_type", |input: &Input| input.by_slug(Some("pages")))]
#[case::by_field_value("by_field_value", by_field_value)]
#[case::next("next", |input: &Input| input.beside("id", Neighbour::Next, Some("entries")))]
#[case::previous("previous", |input: &Input| input.beside("id", Neighbour::Previous, Some("entries")))]
#[case::next_by_date("next_by_date", |input: &Input| input.beside("publishedAt", Neighbour::Next, None))]
#[case::fields_by_slug("fields_by_slug", |input: &Input| ids(field::all_by_slug(&input.reference.manager, &input.text("slug"))))]
#[case::relations("relations", |input: &Input| input.relations("from", Visibility::Published, Direction::Both))]
#[case::relations_from("relations_from", |input: &Input| input.relations("from", Visibility::All, Direction::From))]
#[case::relations_to("relations_to", |input: &Input| input.relations("to", Visibility::All, Direction::To))]
#[case::relations_named("relations_named", named_relations)]
#[case::first_relation("first_relation", first_relation)]
#[case::relation_between("relation_between", relation_between)]
#[case::media("media", media_file)]
#[case::user_by_name("user_by_name", |input: &Input| one(user::by_username(&input.reference.manager, "jane_chief")))]
#[case::user_by_credentials("user_by_credentials", |input: &Input| one(user::by_credentials(&input.reference.manager, "JANE_chief")))]
#[case::users("users", |input: &Input| ids(user::search(&input.reference.manager, "%o%", "-username")))]
#[case::first_admin("first_admin", |input: &Input| one(user::first_admin(&input.reference.manager)))]
fn the_queries_find_the_same(input: Input, #[case] name: &str, #[case] find: fn(&Input) -> Value) {
    let expected = recorded("records/queries")
        .get_bytes(name.as_bytes())
        .unwrap()
        .clone();

    assert_eq!(to_json(find(&input)), to_json(expected));
}

/// Stores a record, changes it, and gives it as the database then has it.
fn write(
    reference: &Reference,
    content_type: &str,
    steps: [&[(&str, &str)]; 2],
) -> Outcome<PhpArray> {
    let manager = &reference.manager;
    let content = Content::of_type(Reference::content_type(content_type))?;
    content.set_status("published")?;
    for step in steps {
        for (name, value) in step {
            content.set_field_value(name, (*value).into(), None)?;
        }
        manager.persist(content.object())?;
        run_now(manager.flush())?;
    }
    let id = content.id()?.unwrap();
    manager.clear()?;
    let content = content::by_id(manager, id)?.unwrap();
    let mut fields = PhpArray::new();
    for field in content.raw_fields()? {
        fields.insert(field.name()?, field.values()?.into());
    }
    let is_published = !content.date("publishedAt")?.is_null();
    Ok(PhpArray::from_iter([
        ("id", id.into()),
        ("author", content.author()?.unwrap().identifier()?.into()),
        ("published", is_published.into()),
        ("fields", fields.into()),
    ]))
}

#[rstest]
fn records_are_stored_as_in_php(reference: Reference) {
    const TAKEN: (&str, &str) = ("slug", "debitis-aut-quia-fugit");
    const HTML: &str = "<p onclick=\"x()\">Hello <script>alert(1)</script><b>you</b></p>";
    let save = |content_type: &str, first: &[(&str, &str)], then: &[(&str, &str)]| -> Value {
        write(&reference, content_type, [first, then])
            .unwrap()
            .into()
    };

    let written = PhpArray::from_iter([
        (
            "taken_slug",
            save("entries", &[("title", "One"), TAKEN], &[]),
        ),
        (
            "taken_again",
            save("entries", &[("title", "Two"), TAKEN], &[]),
        ),
        (
            "taken_in_other_type",
            save("pages", &[("title", "Three"), TAKEN], &[]),
        ),
        ("without_slug", save("entries", &[("title", "Four")], &[])),
        (
            "unsafe_html",
            save(
                "entries",
                &[("title", HTML), ("slug", "five"), ("body", HTML)],
                &[],
            ),
        ),
        (
            "unsafe_change",
            save(
                "entries",
                &[("title", "Six"), ("slug", "six"), ("body", "x")],
                &[("title", HTML), ("body", HTML)],
            ),
        ),
    ]);

    assert_eq!(to_json(written), to_json(recorded("records/writes")));
}
