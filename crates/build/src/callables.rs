//! The functions, filters and tests of `src/Twig/*Extension.php`. The names of
//! the parameters are those of PHP, because a template can use them.

use twig::TwigCallable;
use twig::expression_parser::{Associativity, ExpressionParser};
use twig::node::{Attr, NodeClass};
use twig::util::callable_arguments::Parameter;

/// A parameter that a call must have.
fn required(name: &str) -> Parameter {
    Parameter::required(name)
}

/// A parameter with the default value `null`.
fn optional(name: &str) -> Parameter {
    Parameter::optional_null(name)
}

/// A parameter with the default value `[]`.
fn list(name: &str) -> Parameter {
    Parameter::array_default(name)
}

/// A parameter with a default value.
fn default(name: &str, value: impl Into<Attr>) -> Parameter {
    Parameter::with_default(name, value.into())
}

/// The path of a function of the port.
fn path(name: &str) -> String {
    format!("::bolt::twig::{name}")
}

fn function(name: &str, rust: &str, parameters: Vec<Parameter>) -> TwigCallable {
    TwigCallable::function(name, None)
        .rust(&path(rust), parameters)
        .with_defaults()
}

fn filter(name: &str, rust: &str, parameters: Vec<Parameter>) -> TwigCallable {
    TwigCallable::filter(name, None)
        .rust(&path(rust), parameters)
        .with_defaults()
}

/// A callable whose result is HTML.
fn html(callable: TwigCallable) -> TwigCallable {
    callable.safe(&["html"])
}

/// The functions.
pub fn functions() -> Vec<TwigCallable> {
    [
        choice_functions(),
        record_functions(),
        list_functions(),
        locale_functions(),
        page_functions(),
        image_functions(),
        encore_functions(),
        rich_text_functions(),
    ]
    .concat()
}

/// The filters.
pub fn filters() -> Vec<TwigCallable> {
    [
        record_filters(),
        field_filters(),
        related_filters(),
        text_filters(),
        list_filters(),
        image_filters(),
        php_filters(),
    ]
    .concat()
}

/// The tests, with those of `squirrelphp/twig-php-syntax`.
pub fn tests() -> Vec<TwigCallable> {
    let mut tests = vec![
        TwigCallable::test("json", None).rust(&path("text::is_json"), vec![required("string")]),
        TwigCallable::test("extension", None)
            .rust(&path("extension::exists"), vec![required("name")]),
    ];
    tests.extend(
        [
            ("true", "true"),
            ("false", "false"),
            ("array", "array"),
            ("bool", "bool"),
            ("boolean", "bool"),
            ("callable", "callable"),
            ("float", "float"),
            ("int", "int"),
            ("integer", "int"),
            ("object", "object"),
            ("scalar", "scalar"),
            ("string", "string"),
        ]
        .map(|(name, kind)| {
            let rust = path(&format!("php_syntax::is_{kind}"));
            TwigCallable::test(name, None).rust(&rust, vec![required("value")])
        }),
    );
    tests
}

/// The filters of `squirrelphp/twig-php-syntax`.
fn php_filters() -> Vec<TwigCallable> {
    let mut filters: Vec<_> = ["intval", "floatval", "strval", "boolval"]
        .into_iter()
        .map(|name| filter(name, &format!("php_syntax::{name}"), vec![required("var")]))
        .collect();
    let parameters = vec![required("time"), optional("now")];
    filters.push(filter("strtotime", "php_syntax::strtotime", parameters));
    filters
}

/// The operators of `squirrelphp/twig-php-syntax` that Twig does not have.
pub fn operators() -> Vec<ExpressionParser> {
    [
        (NodeClass::OrBinary, "||", 10),
        (NodeClass::AndBinary, "&&", 15),
        (NodeClass::SameAsBinary, "===", 20),
        (NodeClass::NotSameAsBinary, "!==", 20),
    ]
    .map(|(class, name, precedence)| {
        ExpressionParser::binary(class, name, precedence, Associativity::Left)
    })
    .to_vec()
}

fn excerpt_parameters() -> Vec<Parameter> {
    vec![
        required("content"),
        default("length", 280),
        default("includeTitle", false),
        optional("focus"),
        default("wrap", false),
    ]
}

fn neighbour_parameters() -> Vec<Parameter> {
    vec![
        required("content"),
        default("byColumn", "id"),
        default("sameContentType", true),
    ]
}

fn related_parameters() -> Vec<Parameter> {
    vec![
        required("content"),
        optional("name"),
        default("bidirectional", true),
        optional("limit"),
        default("publishedOnly", true),
    ]
}

fn related_by_type_parameters() -> Vec<Parameter> {
    vec![
        required("content"),
        default("bidirectional", true),
        optional("limit"),
        default("publishedOnly", true),
    ]
}

fn first_related_parameters() -> Vec<Parameter> {
    vec![
        required("content"),
        optional("name"),
        default("publishedOnly", true),
    ]
}

/// `ContentExtension`, `RelatedExtension`, `UserExtension` and
/// `TranslatableExtension`.
fn record_functions() -> Vec<TwigCallable> {
    vec![
        html(function("excerpt", "record::excerpt", excerpt_parameters())),
        function(
            "previous_record",
            "record::previous",
            neighbour_parameters(),
        ),
        function("next_record", "record::next", neighbour_parameters()),
        html(function(
            "icon",
            "record::icon",
            vec![optional("record"), default("icon", "question-circle")],
        )),
        function(
            "taxonomy_options",
            "field::taxonomy_options",
            vec![required("taxonomy")],
        ),
        function(
            "taxonomy_values",
            "field::taxonomy_values",
            vec![required("current"), required("taxonomy")],
        ),
        function(
            "field_factory",
            "field::factory",
            vec![required("name"), optional("definition")],
        ),
        function(
            "find_translations",
            "field::translations",
            vec![required("entity"), optional("locale")],
        ),
        function("related_content", "related::all", related_parameters()),
        function(
            "related_content_by_type",
            "related::by_type",
            related_by_type_parameters(),
        ),
        function(
            "first_related_content",
            "related::first",
            first_related_parameters(),
        ),
        function(
            "related_values",
            "related::values",
            vec![required("source"), required("contentType")],
        ),
        function(
            "getuser",
            "record::user",
            vec![
                optional("username"),
                optional("id"),
                optional("displayname"),
                optional("email"),
            ],
        ),
    ]
}

fn related_options() -> (&'static str, &'static str, Vec<Parameter>) {
    let parameters = vec![
        required("fromContentType"),
        required("toContentTypeSlug"),
        optional("order"),
        default("format", ""),
        default("required", false),
        default("allowEmpty", false),
        default("linkToRecord", false),
    ];
    ("related_options", "choice::related", parameters)
}

/// The lists to choose from of `FieldExtension` and `RelatedExtension`.
fn choice_functions() -> Vec<TwigCallable> {
    let (name, rust, parameters) = related_options();
    let mut functions = vec![function(name, rust, parameters)];
    for (name, rust) in [
        ("list_templates", "choice::templates"),
        ("select_options", "choice::options"),
        ("select_options_url", "choice::options_url"),
    ] {
        functions.push(function(name, rust, vec![required("field")]));
    }
    functions
}

/// The functions of `bolt/article` and `bolt/redactor`.
fn rich_text_functions() -> Vec<TwigCallable> {
    let mut functions = vec![function(
        "has_rich_text",
        "rich_text::is_installed",
        vec![required("name")],
    )];
    for name in [
        "article_includes",
        "article_settings",
        "redactor_includes",
        "redactor_settings",
    ] {
        let rust = format!("rich_text::{name}");
        functions.push(html(function(name, &rust, Vec::new())));
    }
    functions
}

/// `ArrayExtension` and the pager of `ContentExtension`.
fn list_functions() -> Vec<TwigCallable> {
    vec![
        html(function(
            "pager",
            "list::pager",
            vec![
                optional("records"),
                default("template", "@bolt/helpers/_pager_basic.html.twig"),
                default("class", "pagination"),
                default("previousLinkClass", "previous"),
                default("nextLinkClass", "next"),
                default("surround", 3),
            ],
        )),
        function(
            "paginate",
            "list::paginate",
            vec![required("array"), default("pageSize", 10)],
        ),
    ]
}

/// `LocaleExtension`.
fn locale_functions() -> Vec<TwigCallable> {
    vec![
        html(function(
            "__",
            "locale::translate",
            vec![
                required("id"),
                list("parameters"),
                optional("domain"),
                optional("locale"),
            ],
        )),
        function("htmllang", "locale::html_lang", Vec::new()),
        function(
            "locales",
            "locale::all",
            vec![optional("localeCodes"), default("all", false)],
        ),
        function("locale", "locale::info", vec![required("localeCode")]),
        html(function(
            "flag",
            "locale::flag",
            vec![required("localeCode")],
        )),
    ]
}

/// `HtmlExtension`, `AssetsExtension`, `CommonExtension`, `DumpExtension`,
/// `ExtensionExtension`,
/// `FrontendMenuExtension` and `WidgetExtension`.
fn page_functions() -> Vec<TwigCallable> {
    vec![
        function("admin_menu_array", "page::admin_menu", Vec::new()),
        function(
            "asset",
            "page::asset",
            vec![required("path"), optional("packageName")],
        ),
        function(
            "canonical",
            "page::canonical",
            vec![optional("route"), list("params")],
        ),
        html(function(
            "markdown",
            "text::markdown",
            vec![required("content")],
        )),
        function("redirect", "page::redirect", vec![required("path")]),
        function(
            "absolute_link",
            "page::absolute_link",
            vec![required("link")],
        ),
        function(
            "extension_exists",
            "extension::exists",
            vec![required("name")],
        ),
        function("extensions", "extension::all", Vec::new()),
        function("secret", "page::secret", vec![required("slug")]),
        TwigCallable::function("dump", None)
            .rust(&path("page::dump"), vec![Parameter::variadic("vars")]),
        html(function(
            "menu",
            "page::menu",
            vec![
                optional("name"),
                default("template", "helpers/_menu.html.twig"),
                default("class", ""),
                default("withsubmenus", true),
            ],
        )),
        html(function(
            "menu_array",
            "page::menu_array",
            vec![optional("name")],
        )),
        function(
            "countwidgets",
            "page::count_widgets",
            vec![required("target")],
        ),
        function(
            "listwidgets",
            "page::list_widgets",
            vec![required("target")],
        ),
        function("haswidgets", "page::has_widgets", vec![required("target")]),
        html(function(
            "widgets",
            "page::widgets",
            vec![required("target"), list("params")],
        )),
        html(function(
            "widget",
            "page::widget",
            vec![required("name"), list("params")],
        )),
    ]
}

fn encore_functions() -> Vec<TwigCallable> {
    let parameters = || {
        vec![
            required("entryName"),
            optional("packageName"),
            default("entrypointName", "_default"),
            list("attributes"),
        ]
    };
    let entry = || vec![required("entryName"), default("entrypointName", "_default")];
    vec![
        function("encore_entry_js_files", "page::script_files", entry()),
        function("encore_entry_css_files", "page::style_files", entry()),
        function("encore_entry_exists", "page::entry_exists", entry()),
        function("csp_nonce", "page::csp_nonce", vec![required("usage")]),
        html(function(
            "encore_entry_script_tags",
            "page::script_tags",
            parameters(),
        )),
        html(function(
            "encore_entry_link_tags",
            "page::link_tags",
            parameters(),
        )),
    ]
}

fn thumbnail_parameters() -> Vec<Parameter> {
    vec![
        required("image"),
        optional("width"),
        optional("height"),
        optional("location"),
        optional("path"),
        optional("fit"),
        optional("quality"),
    ]
}

fn popup_parameters() -> Vec<Parameter> {
    vec![
        required("image"),
        default("width", 320),
        default("height", 240),
        optional("class"),
    ]
}

fn show_image_parameters() -> Vec<Parameter> {
    vec![
        required("image"),
        optional("width"),
        optional("height"),
        optional("lazy"),
    ]
}

/// `ImageExtension`. The original also names a function `media`, but the
/// method that it calls does not exist.
fn image_functions() -> Vec<TwigCallable> {
    vec![
        html(function("popup", "image::popup", popup_parameters())),
        html(function(
            "showimage",
            "image::show",
            show_image_parameters(),
        )),
        html(function(
            "thumbnail",
            "image::thumbnail",
            thumbnail_parameters(),
        )),
    ]
}

/// `ImageExtension`.
fn image_filters() -> Vec<TwigCallable> {
    vec![
        html(filter("popup", "image::popup", popup_parameters())),
        html(filter("showimage", "image::show", show_image_parameters())),
        html(filter(
            "thumbnail",
            "image::thumbnail",
            thumbnail_parameters(),
        )),
        filter("media", "image::media", vec![required("image")]),
        html(filter("svg", "image::svg", vec![required("image")])),
    ]
}

/// `ContentExtension` and `CommonExtension`.
fn record_filters() -> Vec<TwigCallable> {
    vec![
        html(filter(
            "title",
            "record::title",
            vec![
                required("content"),
                default("locale", ""),
                default("length", 120),
            ],
        )),
        filter(
            "title_fields_names",
            "record::title_field_names",
            vec![required("content")],
        ),
        filter(
            "image",
            "record::image",
            vec![required("content"), default("onlyValues", false)],
        ),
        html(filter("excerpt", "record::excerpt", excerpt_parameters())),
        filter("previous", "record::previous", neighbour_parameters()),
        filter("next", "record::next", neighbour_parameters()),
        filter(
            "link",
            "record::link",
            vec![
                required("contentOrTaxonomy"),
                default("canonical", false),
                optional("locale"),
            ],
        ),
        filter(
            "normalize_records",
            "record::normalize",
            vec![required("records"), default("locale", "")],
        ),
        filter(
            "json_records",
            "record::json",
            vec![
                required("records"),
                default("includeDefinition", true),
                default("options", 0),
                default("locale", ""),
            ],
        ),
        filter("edit_link", "record::edit_link", vec![required("content")]),
        filter(
            "taxonomies",
            "record::taxonomies",
            vec![required("content")],
        ),
        filter(
            "has_path",
            "record::has_path",
            vec![required("record"), required("path")],
        ),
        filter(
            "status_options",
            "record::status_options",
            vec![required("record")],
        ),
        filter("feature", "record::feature", vec![required("record")]),
        filter("record", "record::by_id", vec![required("id")]),
        filter("current", "page::is_current", vec![required("item")]),
        // `CodeExtension` of Symfony.
        filter(
            "file_link",
            "page::file_link",
            vec![required("file"), required("line")],
        ),
    ]
}

/// `FieldExtension` and `TranslatableExtension`.
fn field_filters() -> Vec<TwigCallable> {
    vec![
        filter("label", "field::label", vec![required("field")]),
        filter("type", "field::kind", vec![required("field")]),
        filter(
            "selected",
            "field::selected",
            vec![
                required("field"),
                default("returnsingle", false),
                default("returnarray", false),
            ],
        ),
        filter(
            "date",
            "locale::date",
            vec![required("date"), optional("format"), optional("timezone")],
        ),
        filter(
            "translate",
            "field::translate",
            vec![required("entity"), required("locale")],
        ),
    ]
}

/// `RelatedExtension`.
fn related_filters() -> Vec<TwigCallable> {
    let (name, rust, parameters) = related_options();
    vec![
        filter(name, rust, parameters),
        filter("related", "related::all", related_parameters()),
        filter(
            "related_by_type",
            "related::by_type",
            related_by_type_parameters(),
        ),
        filter(
            "related_first",
            "related::first",
            first_related_parameters(),
        ),
        filter(
            "related_values",
            "related::values",
            vec![required("source"), required("contentType")],
        ),
    ]
}

/// `TextExtension`, `HtmlExtension`, `JsonExtension` and the texts of
/// `ContentExtension` and `LocaleExtension`.
fn text_filters() -> Vec<TwigCallable> {
    vec![
        filter("sanitise", "text::sanitise", vec![required("html")]),
        html(filter(
            "markdown",
            "text::markdown",
            vec![required("content")],
        )),
        html(filter("shy", "text::shy", vec![required("str")])),
        html(filter(
            "placeholders",
            "text::placeholders",
            vec![optional("string"), list("replacements")],
        )),
        html(filter(
            "safestring",
            "text::safe_string",
            vec![
                required("str"),
                default("strict", false),
                default("extrachars", ""),
            ],
        )),
        html(filter(
            "plaintext",
            "text::plain_text",
            vec![required("str")],
        )),
        html(filter(
            "title_case",
            "text::title_case",
            vec![required("str")],
        )),
        filter(
            "desc",
            "page::note",
            vec![required("text"), optional("description")],
        ),
        filter(
            "meaning",
            "page::note",
            vec![required("text"), optional("description")],
        ),
        filter("slug", "text::slug", vec![required("str")]),
        filter(
            "ucwords",
            "text::ucwords",
            vec![required("string"), default("delimiters", "")],
        ),
        filter(
            "format_bytes",
            "text::format_bytes",
            vec![required("bytes"), default("precision", 2)],
        ),
        filter("url_decode", "text::url_decode", vec![required("string")]),
        filter(
            "json_decode",
            "text::json_decode",
            vec![
                required("json"),
                default("assoc", false),
                default("depth", 512),
                default("options", 0),
            ],
        ),
        html(filter(
            "localdate",
            "locale::local_date",
            vec![
                required("dateTime"),
                optional("format"),
                optional("locale"),
                optional("timezone"),
            ],
        )),
    ]
}

/// `ArrayExtension`.
fn list_filters() -> Vec<TwigCallable> {
    vec![
        filter(
            "order",
            "list::order",
            vec![
                required("array"),
                default("on", "-publishedAt"),
                optional("onSecondary"),
                optional("locale"),
            ],
        ),
        filter("shuffle", "list::shuffle", vec![required("array")]),
        filter("length", "list::length", vec![required("thing")]),
    ]
}
