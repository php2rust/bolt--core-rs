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
lists of records are ready: they give the same HTML as the original. The editor
for records is the next part. [PLAN.md](PLAN.md) has the phases,
what is ready, and what will not be ported.

## Start a site

`site` is a site with the theme `base-2021`. Make a copy of it for a new site.
Set `DATABASE_URL` and `APP_SECRET` in `.env.local`, then:

```sh
cd site
cargo run --release -- 127.0.0.1:8000
```

The program cannot make the tables of a new database yet. Use the database of
a Bolt site.

## Tests

```sh
cargo test
```

The expected results are recorded from the original with PHP. The scripts are
in `scripts/record`; each one says how to use it.

`compare/pages.py` compares the pages of a site with those of the original while
both run. `compare/signed_in.py` does this for the control panel: the sign-in,
the permissions of each user, the dashboard and the lists. `compare/editor.py`
sends the same forms of the editor to both, and compares the answers and the
rows of the databases.

## Licence

MIT, as the original: see [LICENSE](LICENSE) and [NOTICE](NOTICE).
