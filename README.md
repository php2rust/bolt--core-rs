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

The port is at its start. [PLAN.md](PLAN.md) has the phases, what is ready,
and what will not be ported.

## Tests

```sh
cargo test
```

The expected results are recorded from the original with PHP. The scripts are
in `scripts/record`; each one says how to use it.

## Licence

MIT, as the original: see [LICENSE](LICENSE) and [NOTICE](NOTICE).
