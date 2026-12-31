//! The content queries, compared with the DQL and the results of PHP
//! (`scripts/record/queries.php`).

use bolt::entity::{Content, Outcome};
use bolt::storage::{ContentQuery, Found, Scope};
use bolt::support::arr;
use php2rs_compatibility_tools::value::{PhpArray, Value};
use rstest::rstest;

use crate::reference::{Reference, recorded, to_json};

fn identifiers(contents: &[Content]) -> Vec<i64> {
    let ids = contents.iter().map(|content| content.id().unwrap());
    ids.map(Option::unwrap_or_default).collect()
}

fn run(reference: &Reference, text: &str, parameters: &PhpArray) -> Outcome<PhpArray> {
    let query = ContentQuery::new(&reference.manager, text, parameters, Scope::Frontend)?;
    let (dql, values) = (query.dql()?, query.parameters());
    let found = match query.fetch()? {
        Found::One(content) => content.map_or(Value::Null, |content| {
            identifiers(std::slice::from_ref(&content))[0].into()
        }),
        Found::Many(pager) => {
            let mut items = identifiers(&pager.entities());
            if parameters.get_bytes(b"random").is_some() {
                items.sort_unstable();
            }
            PhpArray::from_iter([
                ("total", pager.total().into()),
                ("page", pager.page().into()),
                (
                    "items",
                    PhpArray::list(items.into_iter().map(Value::from)).into(),
                ),
            ])
            .into()
        }
    };
    Ok(PhpArray::from_iter([
        ("dql", dql.into()),
        ("parameters", values.into()),
        ("found", found),
    ]))
}

/// The messages of the errors are different: many are errors of PHP itself.
fn without_message(result: &Value) -> Value {
    let result = result.as_array().unwrap();
    let is_error = result.get_bytes(b"error").is_some();
    if is_error {
        "error".into()
    } else {
        result.clone().into()
    }
}

#[rstest]
fn the_queries_have_the_dql_and_the_results_of_php() {
    let reference = Reference::new("en");
    let input = recorded("queries/input");
    let results = input.iter().map(|(name, query)| {
        let query: Vec<&Value> = query.as_array().unwrap().values().collect();
        let text = arr::text(query[0]);
        let result = run(&reference, &text, query[1].as_array().unwrap());
        (
            name.clone(),
            result.map_or_else(|_| "error".into(), Value::from),
        )
    });
    let results: PhpArray = results.collect();

    let expected: PhpArray = recorded("queries/results")
        .iter()
        .map(|(name, result)| (name.clone(), without_message(result)))
        .collect();
    assert_eq!(to_json(results), to_json(expected));
}
