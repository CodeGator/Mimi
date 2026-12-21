# Developing Mimi

## Building and running

```sh
cargo run --release -p mimi-app                  # your own data (%APPDATA%\Mimi)
cargo run -p mimi-app -- --data C:\temp\mimi     # a folder of your choice
```

Installer (needs WiX 5: `dotnet tool install --global wix --version 5.0.2`, then
`wix extension add -g WixToolset.UI.wixext/5.0.2`):

```powershell
powershell -ExecutionPolicy Bypass -File tools\build-installer.ps1
```

## Workspace

| Crate | Purpose |
|---|---|
| `mimi-core` | Everything that is not drawing: crypto, vault, export/import, backup, config, lists |
| `mimi-app` | egui/eframe desktop application |

`mimi-core` has no GUI dependency, so all file-format behaviour is tested without a window.

## Compatibility with MimiDesktop

- `cargo test -p mimi-core` opens fixtures made by MimiDesktop's real code
  (`crates/mimi-core/tests/fixtures`) and writes files to `target/tmp/compat`.
- `node tools/compat.mjs check <path-to-MimiDesktop> target/tmp/compat` opens those files with
  MimiDesktop's own code. `node tools/compat.mjs make <MimiDesktop> <dir>` makes new fixtures
  (only when MimiDesktop itself changes its format).

## Property tests

`crates/mimi-core/tests/properties.rs` checks rules that must hold for any input (export then import
gives back what was exported, merging never alters a password, encryption notices any changed byte,
no text or file makes the parsers panic) on many made-up inputs. `PROPTEST_CASES=1000 cargo test -p
mimi-core --test properties --release` tries far more than the usual 256 (a minute or so). The
encrypted export test is slow (its keys take long to derive) and is `#[ignore]`d, so neither
`cargo test` nor CI runs it; run it on its own with `cargo test -p mimi-core --test properties
--release -- --ignored` (a few seconds; with `PROPTEST_CASES=5000` it takes about half an hour).
A failure is shrunk to a
small example and written to `crates/mimi-core/tests/properties.proptest-regressions`: commit that
file, so the example is tried first from then on.

## Screenshots

`mimi --screenshot out.png --show <scene>[,light] [--width N --height N]` draws a scene over a
made-up vault in a scratch folder and quits. Scenes are listed in `crates/mimi-app/src/screenshot.rs`.

## User guide

- `guide.rs` holds the text (Help > User guide, F1): sections of paragraphs, where "• " starts a
  point and "## " a subheading. `docs.rs` holds the Terms and Privacy pages. Preview
  with `mimi --screenshot guide.png --show guide`.

## Updates

- Help > Check for updates (`updates.rs`, `updates/download.rs`, `updates/install.rs`) is ported from
  Dunbrec. It asks GitHub's latest-release address only when the user chooses it, sending only the
  name "Mimi". Releases must keep tags of the form `v1.2.3`, an installer named
  `Mimi-<version>-x64.msi` and its line in `SHA256SUMS.txt`: installed copies depend on all three.
- Only a copy in the folder the installer recorded (`HKLM\Software\CodeGator\Mimi\InstallFolder`)
  updates itself. Downloads are HTTPS only, from this repository's releases or the two GitHub file
  servers in `FILE_SERVERS`, with size limits, checked against `SHA256SUMS.txt`.
- `--install-update <job>` runs a copy of the program from the temporary folder (the helper): it
  waits for the app to close, checks the installer again while holding it, runs `msiexec /passive`
  and starts Mimi with `--after-update <report>`. The vault is locked before the app closes and
  nothing of it passes to the helper. The report is read once; give new fields a serde default.
- Decision (user): releases are unsigned. The checksum guards the download, not the release: both
  come from the same place. Someone who controls the repository or its release build could publish
  a harmful update; that is accepted and the guide says so.
- Tests never reach GitHub or run an installer: they use `stand_in` / `stand_in_files` and closures.
