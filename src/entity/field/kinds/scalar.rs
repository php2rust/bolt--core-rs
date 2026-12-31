//! The types of fields with one value.

use std::sync::LazyLock;

use php2rs_compatibility_tools::date::DateTimeImmutable;
use php2rs_compatibility_tools::value::{PhpArray, Value, numeric, ops};
use regex::Regex;

use super::class;
use crate::entity::Outcome;
use crate::entity::field::kind::{FieldKind, Role};
use crate::entity::field::{Field, markup, string_of};
use crate::markdown;
use crate::support::{arr, json, str};

/// `CheckboxField`.
pub struct Checkbox;

impl FieldKind for Checkbox {
    fn class(&self) -> &'static str {
        class!("CheckboxField")
    }

    fn name(&self) -> &'static str {
        "checkbox"
    }

    fn roles(&self) -> &'static [Role] {
        &[Role::ScalarCastable, Role::RawPersistable]
    }

    fn set_value(&self, field: &Field, value: Value) -> Outcome<()> {
        let value = match value {
            Value::Array(values) => first(&values),
            other => other,
        };
        let is_checked = match &value {
            Value::String(text) => text.as_bytes() != b"false" && value.is_truthy(),
            other => other.is_truthy(),
        };
        field.store(&Value::Bool(is_checked))
    }

    fn twig_value(&self, field: &Field) -> Outcome<Value> {
        Ok(Value::Bool(first(&field.values()?).is_truthy()))
    }
}

/// `current($values)`.
fn first(values: &PhpArray) -> Value {
    values
        .first()
        .map_or(Value::Bool(false), |(_, value)| value.clone())
}

/// `DateField`.
pub struct Date;

impl FieldKind for Date {
    fn class(&self) -> &'static str {
        class!("DateField")
    }

    fn name(&self) -> &'static str {
        "date"
    }

    fn roles(&self) -> &'static [Role] {
        &[Role::ScalarCastable]
    }

    /// The date in milliseconds, as the date picker takes it.
    fn default_value(&self, field: &Field) -> Outcome<Value> {
        let default = field.defined_default()?;
        if default.is_null() {
            return Ok(default);
        }
        let seconds = DateTimeImmutable::new(&arr::text(&default), None)
            .map_or(0, |date| date.get_timestamp());
        Ok(Value::Int(seconds.saturating_mul(1000)))
    }
}

/// `EmbedField`.
pub struct Embed;

impl FieldKind for Embed {
    fn class(&self) -> &'static str {
        class!("EmbedField")
    }

    fn name(&self) -> &'static str {
        "embed"
    }

    fn value(&self, field: &Field) -> Outcome<PhpArray> {
        let mut value = field.stored_value()?;
        let html = arr::text_of(&value, "html");
        value.insert("responsive", markup(&responsive(&html)));
        value.insert("responsive_inline", markup(&responsive_inline(&html)));
        Ok(value)
    }
}

const RESPONSIVE_OPENING: &str =
    r#"<div style="overflow: hidden; padding-bottom: 56.25%; position: relative; height: 0;">"#;
const RESPONSIVE_STYLE: &str =
    r#"style="left: 0; top: 0; height: 100%; width: 100%; position: absolute;""#;

/// `width="..."` and `height="..."` with a number.
static SIZES: LazyLock<Option<(Regex, Regex)>> = LazyLock::new(|| {
    let width = Regex::new(r#"(?i)width=(['"])([0-9]+)(['"])"#).ok()?;
    let height = Regex::new(r#"(?i)height=(['"])([0-9]+)(['"])"#).ok()?;
    Some((width, height))
});

/// The HTML with `style` in the place of its width, and without its height.
fn resized(html: &str, style: &str) -> String {
    let Some((width, height)) = &*SIZES else {
        return html.to_owned();
    };
    height
        .replace_all(&width.replace_all(html, style), "")
        .into_owned()
}

fn responsive(html: &str) -> String {
    if html.is_empty() {
        return String::new();
    }
    format!(
        r#"<div class="embed-responsive">{}</div>"#,
        resized(html, "")
    )
}

fn responsive_inline(html: &str) -> String {
    if html.is_empty() {
        return String::new();
    }
    let html = resized(html, RESPONSIVE_STYLE);
    format!("{RESPONSIVE_OPENING}{html}</div>")
}

/// `HiddenField`.
pub struct Hidden;

impl FieldKind for Hidden {
    fn class(&self) -> &'static str {
        class!("HiddenField")
    }

    fn name(&self) -> &'static str {
        "hidden"
    }

    fn roles(&self) -> &'static [Role] {
        &[Role::ScalarCastable, Role::RawPersistable]
    }

    fn set_value(&self, field: &Field, value: Value) -> Outcome<()> {
        field.store(&json::decoded(value))
    }

    fn value(&self, field: &Field) -> Outcome<PhpArray> {
        Ok(PhpArray::list([field.setting("default")?]))
    }
}

/// `MarkdownField`.
pub struct Markdown;

impl FieldKind for Markdown {
    fn class(&self) -> &'static str {
        class!("MarkdownField")
    }

    fn name(&self) -> &'static str {
        "markdown"
    }

    fn roles(&self) -> &'static [Role] {
        &[Role::Excerptable, Role::RawPersistable]
    }

    fn text(&self, field: &Field) -> Outcome<String> {
        let source = string_of(&first(&field.values()?));
        Ok(markdown::parse(&source))
    }

    fn parsed_value(&self, field: &Field) -> Outcome<Value> {
        self.text(field).map(Value::from)
    }
}

/// `NumberField`.
pub struct Number;

impl FieldKind for Number {
    fn class(&self) -> &'static str {
        class!("NumberField")
    }

    fn name(&self) -> &'static str {
        "number"
    }

    fn roles(&self) -> &'static [Role] {
        &[Role::ScalarCastable]
    }

    fn value(&self, field: &Field) -> Outcome<PhpArray> {
        let value = field.stored_value()?;
        if value.is_empty() {
            return Ok(value);
        }
        let number = value.get(&0.into()).map_or(0.0, ops::to_float);
        Ok(PhpArray::list([Value::Float(number)]))
    }
}

/// `SlugField`.
pub struct Slug;

impl FieldKind for Slug {
    fn class(&self) -> &'static str {
        class!("SlugField")
    }

    fn name(&self) -> &'static str {
        "slug"
    }

    fn roles(&self) -> &'static [Role] {
        &[Role::ScalarCastable]
    }

    fn set_value(&self, field: &Field, value: Value) -> Outcome<()> {
        let value = match value {
            Value::Array(values) => first(&values),
            other => other,
        };
        let mut slug = str::slug(&arr::text(&value));
        if numeric::is_numeric(slug.as_bytes())
            && !matches!(field.setting("allow_numeric")?, Value::Bool(true))
        {
            let content = field.content()?;
            let definition = content.map(|content| content.definition()).transpose()?;
            let prefix = definition
                .flatten()
                .map_or_default(|definition| arr::text_of(&definition, "singular_slug"));
            slug = format!("{prefix}-{slug}");
        }
        field.store(&PhpArray::list([slug.into()]).into())
    }
}

/// A type that takes its value as JSON.
pub struct JsonText {
    class: &'static str,
    name: &'static str,
}

/// `DataField`.
pub const DATA: JsonText = JsonText {
    class: class!("DataField"),
    name: "data",
};

/// `TemplateselectField`.
pub const TEMPLATE_SELECT: JsonText = JsonText {
    class: class!("TemplateselectField"),
    name: "templateselect",
};

impl FieldKind for JsonText {
    fn class(&self) -> &'static str {
        self.class
    }

    fn name(&self) -> &'static str {
        self.name
    }

    fn set_value(&self, field: &Field, value: Value) -> Outcome<()> {
        field.store(&json::decoded(value))
    }
}

/// A type of an HTML editor: a template always gets HTML.
pub struct Editor {
    class: &'static str,
    name: &'static str,
}

/// `ArticleField` of `bolt/article`.
pub const ARTICLE: Editor = Editor {
    class: "Bolt\\Article\\Entity\\ArticleField",
    name: "article",
};

/// `RedactorField` of `bolt/redactor`.
pub const REDACTOR: Editor = Editor {
    class: "Bolt\\Redactor\\Entity\\RedactorField",
    name: "redactor",
};

impl FieldKind for Editor {
    fn class(&self) -> &'static str {
        self.class
    }

    fn name(&self) -> &'static str {
        self.name
    }

    fn roles(&self) -> &'static [Role] {
        &[Role::Excerptable]
    }

    fn twig_value(&self, field: &Field) -> Outcome<Value> {
        field
            .plain_twig_value()
            .map(|value| markup(&string_of(&value)))
    }
}
