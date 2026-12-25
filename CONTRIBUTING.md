# Contributing

Thank you for helping with Video Audio Sync Route. Reports, wishes and code are all welcome.
You can write in English or German.

## Report a problem

Open an [issue](../../issues/new/choose) and pick "Bug report". It helps a lot to say:

- the version of the app (settings, "About") and your system (for example Windows 11,
  Ubuntu 24.04 with Wayland),
- what you did, what you expected and what happened instead,
- what was playing: a file (which format) or a stream (which kind of address),
- which output devices were involved, for example Bluetooth headphones.

Please do not post addresses of private streams or passwords.

## Wish for something

Open an issue and pick "Feature request". Describe what you want to do, not only the
button you have in mind: the situation often suggests a better solution.

## Report a security problem

Please do not open a public issue. Use
["Report a vulnerability"](../../security/advisories/new) instead, which reaches the
maintainer privately.

## Change the code

1. For anything larger than a small fix, open an issue first, so that nobody builds
   something that does not fit.
2. Fork the repository and make a branch.
3. Set up: Node.js, pnpm, Rust, mpv, ffmpeg (for the tests) and the
   [Tauri system packages](https://tauri.app/start/prerequisites/). Then:

   ```sh
   pnpm install
   pnpm tauri dev
   ```

4. Before you open the pull request, run what the CI runs:

   ```sh
   pnpm build
   pnpm test
   cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
   cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
   cargo test --manifest-path src-tauri/Cargo.toml -- --include-ignored
   ```

5. Open the pull request against `main` and say what changes for the user.

### Rules in short

The full working rules are in German in [docs/richtlinien](docs/richtlinien). The most
important ones:

- Names, comments and commit messages are in English. Documentation is in English too.
- Every text of the interface exists in German and English, in `src/i18n.ts`; messages
  of the backend in `src-tauri/src/error.rs`.
- What the app can do, it can do both from its window and over the
  [REST interface](docs/rest-api.md). A new function gets a command and a route.
- Logic gets unit tests. Tests that need mpv are marked `#[ignore]`.
- No `unwrap` or `expect` outside tests.
- Documentation changes in the same commit as the code: `README.md`, `docs/features.md`,
  `docs/rest-api.md`, `docs/architecture.md` and, for what users notice, `CHANGELOG.md`.
- Commit messages: a short line in the imperative ("Add …", "Fix …"), then why.

How the app is built is described in [docs/architecture.md](docs/architecture.md).
