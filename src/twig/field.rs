//! Port of `src/Twig/FieldExtension.php`, `TranslatableExtension.php` and the
//! taxonomies of `ContentExtension.php`.

use php2rs_compatibility_tools::value::{PhpArray, Value, ops};
use twig::runtime::{Call, R};

use crate::entity::{Entity, Field, Taxonomy};
use crate::repository::{content, taxonomy};
use crate::site;
use crate::support::arr;
use crate::support::collection::{COLLECTION, Collection};
use crate::twig::{Arguments, or_null, warn};

/// `fieldFactory()`: a new field.
pub fn factory(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let arguments = Arguments(arguments);
    let mut definition = arguments.array(1);
    if definition.is_empty() {
        definition.insert("type", "generic".into());
    }
    let field = Field::from_definition(&definition, &arguments.text(0)?, "")?;
    Ok(field.value())
}

/// `getLabel()`.
pub fn label(_: &Call<'_>, arguments: Vec<Value>) -> R {
    Ok(match Field::of_value(Arguments(arguments).value(0)) {
        Some(field) => field.setting("label")?,
        None => Value::Null,
    })
}

/// `getType()`.
#[expect(
    clippy::unnecessary_wraps,
    reason = "compiled templates call all functions in one way"
)]
pub fn kind(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let field = Field::of_value(Arguments(arguments).value(0));
    Ok(or_null(field.map(|field| field.kind().name())))
}

/// `getSelected()`: the records that a field of the type `select` names.
pub fn selected(call: &Call<'_>, arguments: Vec<Value>) -> R {
    let arguments = Arguments(arguments);
    let field = Field::of_value(arguments.value(0)).filter(|field| field.kind().name() == "select");
    let definition = match &field {
        Some(field) => field.definition()?,
        None => PhpArray::new(),
    };
    let names_records = matches!(
        arr::isset(&definition, "values"),
        Some(Value::String(values)) if values.as_bytes().contains(&b'/')
    );
    let Some(field) =
        field.filter(|_| names_records && arr::text_of(&definition, "mode") != "format")
    else {
        return warn(
            call,
            "Incorrect usage of `selected`-filter",
            "The `selected`-filter can only be applied to a field of `type: select`, and it must \
             be used as a selector for other content, and without `mode: format`.",
        );
    };
    let ids: Vec<i64> = field.values()?.values().map(ops::to_int).collect();
    let services = site::current()?.services()?;
    let records = content::by_ids(
        services.manager(),
        ids.iter().copied().map(Value::Int).collect(),
    )?;
    let mut entries = Vec::with_capacity(records.len());
    for record in records {
        let id = record.id()?;
        let position = ids.iter().rposition(|held| Some(*held) == id);
        entries.push((position, record.value()));
    }
    entries.sort_by_key(|(position, _)| *position);
    let mut records = entries.into_iter().map(|(_, record)| record);
    let is_multiple = arr::isset(&definition, "multiple").is_none_or(Value::is_truthy);
    if arguments.is_on(1) || (!arguments.is_on(2) && !is_multiple) {
        return Ok(records.next().unwrap_or(Value::Bool(false)));
    }
    Ok(PhpArray::list(records).into())
}

/// `findTranslations()`: the translation in one locale, or all by locale.
pub fn translations(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let arguments = Arguments(arguments);
    let mut translations = PhpArray::new();
    if let Some(field) = Field::of_value(arguments.value(0)) {
        for translation in field.translations()? {
            translations.insert(translation.locale()?, translation.value());
        }
    }
    let locale = arguments.optional_text(1)?;
    Ok(match locale.filter(|locale| !locale.is_empty()) {
        Some(locale) => or_null(arr::isset(&translations, &locale).cloned()),
        None => translations.into(),
    })
}

/// `translate()`: sets the locale of a field.
pub fn translate(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let arguments = Arguments(arguments);
    let locale = arguments.text(1)?;
    if let Some(field) = Field::of_value(arguments.value(0))
        && !locale.is_empty()
    {
        field.set_locale(Some(&locale))?;
    }
    Ok(arguments.value(0).clone())
}

/// One entry of a list to choose from.
fn option(key: &str, value: Value) -> Value {
    let mut option = PhpArray::new();
    option.insert("key", key.into());
    option.insert("value", value);
    option.into()
}

/// `taxonomyOptions()`: the entries of a list to choose a taxonomy.
pub fn taxonomy_options(_: &Call<'_>, arguments: Vec<Value>) -> R {
    let definition = Arguments(arguments).array(0);
    let mut options = Vec::new();
    if Field::definition_allows_empty(&definition) {
        options.push(option("", "".into()));
    }
    let mut names = arr::isset(&definition, "options").map_or_default(arr::cast);
    if arr::text_of(&definition, "behaves_like") == "tags" {
        let services = site::current()?.services()?;
        let kind = arr::text_of(&definition, "slug");
        for taxonomy in taxonomy::of_kind(services.manager(), &kind)? {
            names.insert(taxonomy.slug()?, taxonomy.name()?.into());
        }
    }
    for (key, name) in &names {
        options.push(option(&arr::key_text(key), name.clone()));
    }
    Ok(Collection::value(COLLECTION, PhpArray::list(options)))
}

/// `taxonomyValues()`: the taxonomies of a record of one type, and their
/// orders.
pub fn taxonomy_values(call: &Call<'_>, arguments: Vec<Value>) -> R {
    let arguments = Arguments(arguments);
    let definition = arguments.array(1);
    let kind = arr::text_of(&definition, "slug");
    let has_order = !arr::is_empty(&definition, "has_sortorder");
    let mut slugs = Vec::new();
    let mut orders = Vec::new();
    for pair in twig::runtime::iteration::pairs(call.env, arguments.value(0))? {
        let Some(taxonomy) = Taxonomy::of_value(&pair.1) else {
            continue;
        };
        if taxonomy.kind()? == kind {
            slugs.push(taxonomy.slug()?.into());
            orders.push(if has_order {
                taxonomy.read("sortorder")?
            } else {
                0.into()
            });
        }
    }
    if slugs.is_empty() && !Field::definition_allows_empty(&definition) {
        let options = arr::isset(&definition, "options").map_or_default(arr::cast);
        slugs.push(or_null(options.first().map(|(key, _)| key.to_value())));
        orders.push(0.into());
    }
    let lists = [slugs, orders].map(|list| Collection::value(COLLECTION, PhpArray::list(list)));
    Ok(PhpArray::list(lists).into())
}
