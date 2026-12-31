# Working in this repository

This repository is BMO's face, `bmo-face`: the face's core, the display, the editor, the server behind
both and the `face/expression` tool entry, and the editor again as a console bundle. It knows no other unit's code.
BMO's accounts are read from its archive at the address a setting names, and its listener routes are
reached at the console's address; nothing of BMO's is imported.

## Rules

- **A document is optional.** Where one is written, it states concise structural facts and goals only, as
  "feature A works through B"; an existing one that says far more may be cut down to that.
- **Base libraries.** Two are for the console screen alone: bmo-ui's release, the one bmo-chat's
  `shared-versions.toml` pins, is vendored under `client/vendor/` and named in the screen's manifest,
  the bundle built on it while the standalone screens do not extend it; and bmo-chat's
  `bmo-console-face` crate serves the console face from the server, the server's test reading the
  manifest it serves through that crate's reading. bmo-chat's `bmo-chain` is the server's client of the
  account service, and bmo-app-sdk's `bmo-app-transport` is the road its calls travel. bmo-app-sdk's
  `bmo-app-testing` is the tests'
  stand-in account service. BMO is reached over the address a setting names. The testbed's dependency sweep
  fails on anything else.
- **English in code, comments, tests, documents and commit messages.** Every word a person reads on
  the screen stands in the language packs under `client/i18n/locales/` (`ko`, `en`, `ja`, `zh-CN`, every
  pack holding the same keys), named by key; Japanese and Chinese stand there alone besides the README's
  translations. The Korean the code still holds is
  the debt `korean-ledger.json` records file by file; a file it does not name is allowed none, and the
  ledger only shrinks.
- **No personal data in code, comments, documents, test fixtures or commit messages.**
  `docs/PERSONAL-DATA.md` states what that forbids, the values it allows and where a value belongs; a
  test's data is a neutral name and value, and `tests/personal-data.test.ts` is the pattern check.
- **Tests live in `tests/`:** the core's in `core/tests/`, the server's integration tests in
  `server/tests/`, the native displayer's in `displayer/tests/`, the screen's in `client/tests/`, and the expression document's statement's, the
  core's WebAssembly build's and the development copy's in the root `tests/`, with their support under
  `tests/support/`. A unit test of a private helper stands beside it
  in the crate.
- **One Cargo workspace at the root**, whose members are `core/`, `displayer/` and `server/`. The root Bun project
  holds `src/`, `scripts/` and `tests/`; `client/` is a Bun project of its own, with its own manifest and
  lockfile.
- **The face is drawn once, in the core.** The geometry, the blend, the drivers and the document's
  check stand in `core/` alone; the screen draws what its WebAssembly build answers and keeps only the
  SVG, the sound's decoding and the editor's handling. After a change under `core/`, `bun
  scripts/core.ts` builds `src/wasm/` again, which needs the `wasm32-unknown-unknown` target and the
  `wasm-bindgen` command at the version the core locks; the root's test fails until it is built.

## Checks

A change moves through three stages in order:

1. Writing: `bmo-testbed cargo check --workspace --all-targets` for the crates (through the testbed's
   Cargo verb, in the shared build directory), and `bun run check:types` for the expression document
   and the scripts.
2. Review: read the whole diff against what the change is for and the document governing it, then
   `bmo-testbed cargo clippy --workspace --all-targets -- -D warnings` and `cargo fmt --all --check`
   (108 columns, 2-space indentation, as `rustfmt.toml` sets). `testbed.toml` declares no Rust step:
   a deployment's Cargo workspace check runs the same format and lint over every member wherever a
   change marks a crate.
3. Verification: the test targets the change touched, then the suite `testbed.toml` declares once.

The suite runs the crates' tests, the root Bun test files, and the screen's check script, which is its
typecheck and its domain tests. The version is the set's, read off the git tag when a build is made and handed to it as `BMO_VERSION`; the manifests' versions are a placeholder that never moves. It moves only at a release the owner declares, as bmo-chat's `docs/conventions.md` 「Versions」 states; a commit, a deploy, a fix or a contract change moves none, and a deployment is told apart by its commit.
