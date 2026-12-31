# Rules for this repository

- Read [PLAN.md](PLAN.md) first.
- Match the behaviour of bolt/core 6.1.10. Expected results in the tests come
  from PHP (`scripts/record`), not from memory.
- The first line of a module names the PHP file that it ports.
- Use the ported Symfony, Doctrine and Twig packages as the original uses the
  PHP packages. Correct a defect of a port in the repository of that port, with
  a test there.
- Do not translate code with a copyleft licence. Bolt uses two such libraries:
  `enshrined/svg-sanitize` (GPL) and `ezyang/htmlpurifier` (LGPL). Use Rust
  crates in their place.
- Do not add the Redactor editor. It is a commercial product.
- Do not send issues or pull requests to the repositories of the Bolt project:
  its AI policy does not permit them from an agent.
- Style: the Google Rust style guide, as lints in `Cargo.toml`. Format with
  `cargo +nightly fmt --all`. `cargo clippy --all-targets -- -D warnings` must
  pass.
- No code, configuration or templates in string constants: use real files.
- One binary for all integration tests: add new files to `tests/main.rs`.
- There is no CI. Run the checks before a merge.
