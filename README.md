<a href="https://php2rust.io"><img src="https://raw.githubusercontent.com/php2rust/.github/main/php2rust.svg" alt="php2rust — PHP to Rust" width="360" height="88"></a>

[Website](https://php2rust.io) · [All projects](https://github.com/php2rust)

_php2rust is an independent project. It is not affiliated with, or endorsed by, the authors of the original PHP software._

# bolt--core-rs

An unofficial Rust port of [bolt/core](https://github.com/bolt/core) 6.1.10,
the core of the Bolt CMS. It uses the ported
[Symfony](https://github.com/php2rust/symfony--symfony-rs),
[Doctrine](https://github.com/php2rust/doctrine--orm-rs) and
[Twig](https://github.com/php2rust/twigphp--twig-rs) packages of php2rust.

**Unofficial.** Not affiliated with, or endorsed by, the Bolt project.

## State

The public pages of a site, the sign-in, the permissions, the dashboard and the
lists of records are ready, and so are the editor for records, the users, the
files, the uploads, the thumbnails, the translations and the other pages of the
control panel. They give the same HTML as the original. The API with JSON-LD,
JSON:API, JSON and GraphQL is ready too, and so are the console commands, with
the migrations of the database and the test content. [PLAN.md](PLAN.md) has the
phases, what is ready, and what will not be ported.

## Start a site

`site` is a site with the theme `base-2021`. Make a copy of it for a new site.
Set `DATABASE_URL` in `.env.local`, then:

```sh
cd site
cargo run --release -- bolt:setup
cargo run --release -- 127.0.0.1:8000
```

`bolt:setup` makes the tables, a secret for the site, the first user and, if you
want it, test content. To use the database of a Bolt site instead, give its
address in `DATABASE_URL`. `cargo run --release -- list` shows all commands.

The control panel needs the scripts and styles of Bolt. They are not in this
repository. Copy them to the folder `public` of the site: the folder `assets` of
[bolt/assets](https://github.com/bolt/assets), and `Resources/public` of
[php-translation/symfony-bundle](https://github.com/php-translation/symfony-bundle)
as `bundles/translation`. The pages of the API for people need
`src/Symfony/Bundle/Resources/public` of
[api-platform/core](https://github.com/api-platform/core) as
`bundles/apiplatform`.

## Move a site to the port

[MIGRATING.md](MIGRATING.md) has the steps for a site that runs with PHP, with
its own code and extensions. `examples/reference-extension` is an extension to
copy.

## Parts for other projects

These crates do not depend on Bolt:

| Crate | What it ports |
| --- | --- |
| `crates/doctrine-migrations` | The commands of Doctrine Migrations, with SQL files |
| `crates/doctrine-fixtures` | Doctrine Fixtures and its command |
| `crates/faker` | The English texts, names and numbers of Faker, with the same values as PHP for a seed |
| `crates/twig-extensions` | The filters of `jasny/twig-extensions` for arrays, regular expressions and texts |

## Tests

```sh
cargo test
```

The expected results are recorded from the original with PHP. The scripts are
in `scripts/record`; each one says how to use it.

The programs in `compare` send the same requests to the port and to the
original while both run. They compare the answers, the rows of the databases and
the files. Each one says how to use it.

| Program | What it compares |
| --- | --- |
| `pages.py` | The public pages |
| `signed_in.py` | The sign-in, the permissions of each user, the dashboard and the lists |
| `editor.py` | The forms of the editor |
| `administration.py` | Users and profiles |
| `password_reset.py` | The password reset, with its mails |
| `files.py` | The file manager, the file editor and the media library |
| `uploads.py` | Uploads, select options, embeds and the files of the text editors |
| `thumbnails.py` | The smaller copies of images, with their pixels |
| `translations.py` | The pages with the translations, with their files |
| `pages_of_site.py` | Logs, cache, maintenance mode, extensions, About and the widgets |
| `api.py` | The API: records, filters, formats, errors and documents |
| `api_writes.py` | The changes that the API makes |
| `graphql.py` | The queries and changes of GraphQL |
| `console.py` | The commands: their output, the database and the files |
| `fixtures.py` | All rows of the test content |
| `databases.py` | The commands on MySQL and PostgreSQL. The other programs that change a site can use these databases too |

## Licence

MIT, as the original: see [LICENSE](LICENSE) and [NOTICE](NOTICE).
