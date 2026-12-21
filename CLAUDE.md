# Mimi: instructions for Claude

Read `HANDOFF.md` before working here (status, decisions, traps) and `docs/development.md` (how the
code works). This file holds the rules that must never be missed.

## Always

- **Files stay compatible with MimiDesktop** (the Electron app this one replaces): the vault
  (`vault.enc`, formats 1 and 2), export files, backup zips and `config.json`. Never change a
  byte-level detail (KDF parameters, AAD, field names, JSON key order) without running
  `cargo test -p mimi-core` and, for the Node cross-check, `tools/compat.mjs` (see
  `docs/development.md`). The fixtures in `crates/mimi-core/tests/fixtures` were made by
  MimiDesktop's own code: never regenerate them to make a test pass.
- **Never run, test or experiment against the owner's real vaults** (MimiDesktop's or Mimi's own).
  Tests, screenshots and the Node tool use scratch folders under `target/` or the temp folder only;
  test runs of the app use `--data <scratch folder>`.
- **Mimi finds and migrates nothing.** Its own folder is `%APPDATA%\Mimi`; the data location is
  configurable. No code that looks for MimiDesktop's or any other app's folders.
- **Secrets never leave the process unencrypted** except by the user's explicit action (copy,
  export, print: the last two ask for the master password first, see `reauth.rs`). Never log them, put them in error text, or send them to a network. (The only network use is the
  user-started update check and download, `updates.rs`: it sends nothing but the name "Mimi".)
  Passwords handled in code are `zeroize`d when done.
- **No `unsafe`** (forbidden by the workspace lints). Keep `cargo clippy -- -D warnings` clean.
- **Stage files by name** (`git add <paths>`), never `git add -A`. Don't push unless asked.
- **The handoff stays short:** current status, open work, standing decisions, serious traps;
  replace lines rather than adding sections. The README stays a summary.
- **Use the latest stable Rust:** if the pin (`RUST_VERSION` in `check.yml` and `release.yml`) is
  behind `rustc --version`, raise the pin in both rather than changing code for the older one.
- **No scripted mouse or keyboard** against the desktop, and no sweeps of personal folders,
  without asking. Window screenshots (`mimi --screenshot file.png --show <scene>`) are fine.
- **Explain technical options plainly and recommend one** before planning it.

## Checks

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## Releasing

Releases are made by pushing to the `release` branch, which runs `.github/workflows/release.yml`
(checks, MSI installer, portable zip, `SHA256SUMS.txt`, a *draft* GitHub release). The release is
not done until it is published (`gh release edit v<version> --draft=false --latest`) and
`Cargo.toml`'s version is bumped for the next one. Do this only when the user asks for a release,
and tell them each step you took.
