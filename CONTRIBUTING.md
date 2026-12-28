# Contributing

The [developer guide](docs/developer-guide.md) explains how to build, test and
change MemForge.

## Before you commit

```sh
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

CI runs the same checks. The integration tests start a fixture process and
attach only to that. On macOS they need root:

```sh
CARGO_TARGET_AARCH64_APPLE_DARWIN_RUNNER=sudo cargo test --workspace
```

Performance changes to the scanner need numbers from `cargo bench` before and
after. The fixture and the benchmark data stay the same, so results compare.

## Commits

Commit messages follow [Conventional Commits](https://www.conventionalcommits.org):

```text
<type>(<scope>): <summary in the imperative, lower case, no full stop>

<why the change is needed, if the summary does not already say it>
```

- Types: `feat`, `fix`, `perf`, `refactor`, `test`, `docs`, `build`, `ci`, `chore`.
- The scope is the crate without its prefix, such as `core` or `cli`.
- One logical change per commit. Every commit on `main` builds and passes its
  tests, so `git bisect` stays useful.

## Branches

- `main` is the only long-lived branch.
- Larger work happens on `feat/<topic>` or `fix/<topic>` and is rebased onto
  `main` before it is merged.
- `wip/<topic>` holds unfinished experiments and is never merged as it is.

## Code

- `memforge-core` contains no OS code and forbids `unsafe`.
- Every `unsafe` block needs a `SAFETY:` comment that explains why it is sound.
- Treat everything read from another process as untrusted input.
- Never log memory contents.
- Before adding a dependency, check its maintenance, license and supported
  platforms, and say in the commit why it is needed.

## Definition of done

A feature needs an implementation, tests, error handling, documentation and an
entry in the [changelog](CHANGELOG.md). A platform counts as supported only
once its backend has passed its tests on that platform. Compiling is not
enough.
