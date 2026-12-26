# tiny_http 0.12.0, with one fix

A copy of <https://crates.io/crates/tiny_http> (MIT or Apache 2.0, see the licence files)
without its tests, benches and examples. The only change, besides two silenced
warnings, is in `src/util/task_pool.rs`:
of several connections that came at once, some were never answered while the others
stayed open. The test `connections_that_come_at_once_are_all_answered` in
`src-tauri/src/http.rs` shows it.

Can go once a released version has the fix: remove this folder and `[patch.crates-io]` in
`src-tauri/Cargo.toml`.
