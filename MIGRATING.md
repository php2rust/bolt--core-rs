# How to move a Bolt site to Rust

This page is for a site that runs on Bolt 6 with PHP. The last part has the
notes for other applications that use Symfony.

## Before you start

Look at four things. They decide how much work the site needs.

1. **PHP code in `src`** and extensions in `composer.json`. Each one must be
   ported. The extensions for news, weather and configuration notices are ready.
2. **The templates of the theme.** The build names each function, filter and tag
   that is missing. PLAN.md lists those that are not ported.
3. **`allow_twig: true`** in `config/bolt/contenttypes.yaml`. Twig code in the
   content of a field works. The own Twig functions of a site work there when
   the site gives the list `FUNCTIONS`: see `functions` in `Code` below.
4. **The editors Redactor and Article.** They need the licence and the files of
   the original site.

## Steps

1. Copy the folder `site` of this repository. It is a small crate that depends
   on `bolt`.
2. Copy `config/bolt`, `translations`, `public/theme` and `public/files` from
   the original. The folder names stay the same.
3. Name the theme in `build.rs`. The build compiles its templates. Write the
   parameters of `config/services.yaml`, such as `app_locales` and
   `bolt.table_prefix`, in `settings()` in `src/main.rs`.
4. Put `DATABASE_URL`, `MAILER_DSN` and the `APP_SECRET` of the original in
   `.env.local`. With the same secret, the cookies of "remember me" stay valid.
5. Use the database as it is. SQLite, MySQL and PostgreSQL work. Then run
   `cargo run --release -- doctrine:migrations:version --add --all`, because the
   port has its migrations as SQL files with other names.
6. Copy the scripts and styles of the control panel as [README.md](README.md)
   says.
7. Run the original and the port at the same time, with a copy of the database
   for each. Compare them with the programs in `compare`, `pages.py` first.
   Clear the cache of PHP before each comparison.

The options of Bolt that read `php.ini`, such as the maximum size of an upload,
are options of the server here. See `site/src/main.rs`.

## The PHP code of the site

What PHP finds with its container and with attributes, a site gives in the value
`bolt::extension::Code`. Put it in `code` of `settings()` in `src/main.rs`.

| In PHP | In the port |
| --- | --- |
| A controller in `src/Controller` | `controllers`: a function that declares the class with `bolt::controller::class` and its actions with `action` |
| `#[Route]` | `last_routes`: a file with YAML |
| The first part of `config/routes.yaml` | `routes`: a file with YAML |
| A listener or a subscriber | `listeners`: a function that calls `bolt::events::listen` |
| A Twig extension | `twig`: a function that makes it |
| An entity in `src/Entity` | `entities`: a function that declares the classes with `EntityClass` and gives their names |
| A command in `src/Command` | `commands`: a function that makes them |
| A type of field | `fields`: a function that gives one or more `FieldKind` |
| The folder `templates` | `templates`: the list `TEMPLATES` that `bolt_build::compile` makes |
| Own Twig functions in the content of a field | `functions`: the list `FUNCTIONS` that `bolt_build::compile_with` makes |

The build script must know the own functions, filters and tags of Twig. Use
`bolt_build::compile_with` there, with the same Twig extension.

## An extension

An extension of Bolt is a crate with a function that gives a
`bolt::extension::Extension`. Add it to the list `extensions` of `settings()`. It
has the same `Code` as a site, and also a menu, a widget, settings and
`initialize`, which runs for each controller.

`examples/reference-extension` is the port of the example that Bolt gives to
people who write an extension. Copy it to start. It has a route, a controller, a
listener, a widget and a function for templates. To see it in a site, run this in
the folder `site`:

```sh
cargo run --release --features reference-extension -- 127.0.0.1:8000
```

## Notes for other Symfony applications

These points cost time in this port, and they are not special to Bolt.

**Security without the bundles**

- Give the token storage *without* usage tracking to `ContextListener` and to the
  authenticator for "remember me". Else each page starts a session.
- Register the listeners for `AuthenticationSuccessEvent` with the name of its
  alias.
- Declare the classes that the session stores. Else the user or the error of
  a wrong sign-in is lost without an error.

**Doctrine entities**

- Declare each entity and each of its subclasses with `entity_classes::declare`.
  The forms, the serializer and the property accessor read that list.
- A lifecycle callback must also be a method in the `ClassInfo` of the entity.
- The metadata driver needs `ClassNames` for the commands that list all classes.
- There are two families of date objects. Read a date with
  `date::object::date_of()`, which knows both.

**Templates**

- An object must list its methods in `PhpObject::methods()`. A method that is not
  in the list gives `null`.
- In Symfony 8, `app.request.get()` does not exist. A template of an older
  version gets `null` from it, without an error.
- A function of the application needs `with_defaults()` to get default values and
  named arguments.

**HTTP**

- `LocaleListener` needs the router, else the routes with `_locale` fail.
- Set the session option `cache_limiter` to `0`, as FrameworkBundle does.
- Set the limits for uploads in `Ini` and in `ServerConfig`. The defaults are those
  of PHP and nginx.
- `HeaderBag::set()` with `false` adds a second value.
- Turn on the feature `intl` of http-foundation if the site has more than one
  language.
- Relative paths in PHP code start at the folder `public`.

**Validation and mail**

- The constraint `Url` of Symfony 8 asks for a top-level domain. Set `requireTld`
  to false to accept `http://localhost`.
- The mail listener needs a `TwigEnvironment`, and a `DefaultHtmlToTextConverter`
  for the text part.

**Comparison with PHP**

- PHP's own web server ignores `DATABASE_URL` from the environment when `.env`
  has it. Use a `.env.local`.
- Records with the same time have no order on MySQL and PostgreSQL. Give the test
  records different times, else the comparison changes from run to run.
- Two equal refusals prove nothing. Check that each case reaches its page.
- Load the server in rounds after each phase and look at its memory. PHP frees all
  objects after a request, but a cycle of `Arc` stays.
