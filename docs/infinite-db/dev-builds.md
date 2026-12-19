# Testing unpublished infinite-db and reader builds

SES is the test bed for infinite-db and infinite-db-reader. A new engine or
reader version is published to crates.io only after SES has been tested
against it. Until then, SES can build against the unpublished code in one of
two ways. When the version is published, both go away and `Cargo.toml` uses
plain crates.io pins again.

## 1. On your own machine (fastest loop)

Point Cargo at your local checkout in `D:\SES2027\.cargo\config.toml`. This
file is ignored by git, so the patch never reaches GitHub or anyone else's
build.

```toml
[patch.crates-io]
infinite-db = { path = "D:/Rust/infinitedb/infinitedb/crates/infinite-db" }
infinite-db-reader = { path = "D:/Rust/infinitedb/infinitedb/crates/infinite-db-reader" }
infinite-db-vkey = { path = "D:/Rust/infinitedb/infinitedb/crates/infinite-db-vkey" }
```

Bump the version in the infinitedb crates first (for example 0.5.2 and
0.1.2). Cargo only uses a patch whose version matches what SES's `Cargo.toml`
asks for. So also change the pins on your SES branch to `=0.5.2` and `=0.1.2`.

Never put a `path = "D:/..."` patch in the root `Cargo.toml`. It breaks every
build that is not on your machine, including CI and cloud sessions (this
happened once and was removed in PR 122).

## 2. On a shared SES branch (CI and cloud sessions can build it)

Push the engine work to a branch of github.com/joneseysinno/infinitedb, then
pin that exact commit in SES's root `Cargo.toml` on the SES branch:

```toml
[workspace.dependencies]
infinite-db = "=0.5.2"
infinite-db-reader = "=0.1.2"

[patch.crates-io]
infinite-db = { git = "https://github.com/joneseysinno/infinitedb", rev = "<commit>" }
infinite-db-reader = { git = "https://github.com/joneseysinno/infinitedb", rev = "<commit>" }
infinite-db-vkey = { git = "https://github.com/joneseysinno/infinitedb", rev = "<commit>" }
```

Use `rev`, not `branch`: a rev is a fixed commit, so `Cargo.lock` and every
machine build the same code. Move the rev forward as the engine changes.

## 3. Publish, then switch back

1. Tests pass in SES against the patched build (`cargo test --workspace`).
2. Publish infinite-db, then the reader (the reader depends on the engine).
3. In SES, delete the `[patch.crates-io]` block (and your local
   `.cargo/config.toml` patch), keep the `=` pins, run `cargo update -p
   infinite-db -p infinite-db-reader`, and test once more.
4. Update `docs/infinite-db/feedback.md`: mark the rows the release closed.

A crates.io version can never be changed once published, so anything found
after publishing ships as the next patch version.
