# Handoff

Mimi 2.5.0 (2.4.0 is released): a Rust/egui rewrite of MimiDesktop (Electron, v1.4.0) as a feature-for-feature port,
whose vault, export, backup and settings files it still reads and writes as MimiDesktop does (as of 2.1.0; pre-2.0 compatibility is no longer a goal, but the vaults Mimi writes now must not be broken without asking). Patterned on the Dunbrec repo (layout, lints, CI, installer).
Current version branch: `2.5.0` (unreleased). Releases follow "Release to GitHub" in `CLAUDE.md`.

## Status

- `mimi-core`: done and tested (crypto, vault formats 1 and 2, export/import, LastPass CSV,
  merge, backup zip, config, query/paging/expiry, password strength/generator, lockout).
  Existing files must keep opening: fixtures made by MimiDesktop's code are regression tests
  (`tests/compat.rs`). MimiDesktop itself no longer matters.
- `mimi-app`: all screens and flows written and compiled; checked by `--screenshot` only, **not yet
  used by hand for a long time**. Expect rough edges.
- Repo setup copied from Dunbrec.

## Open work

- A second copy asks the first to come forward (`instance.rs`, `mimi.show`).
- Print: the page is never written to a file or sent to a browser. `print.rs` shows it in a WebView2
  window inside Mimi (`wry`/`tao`, own thread, page from memory via a `mimi` custom protocol, private
  profile in the temp folder, deleted on close). It prints on load and closes after printing or on lock.
- Browser autofill (Chrome, `docs/autofill.md`): off until Options > Browser autofill. `mimi-host.exe` (crate
  `mimi-host`) relays the unpacked `extension/` to a pipe that Mimi opens (`autofill.rs`); the helper verifies
  the server with the key in `autofill.key`; a browser pairs by a code and is kept as a hash in `config.json`
  (`autofillClients`); every fill needs the user to press Fill in Mimi. `MIMI_AUTOFILL_KEY_DIR` marks a dev run.
  Not yet published as an extension (its ID is the dev one in `EXTENSION_IDS`).
- Welcome tour (`tour.rs`, ported from Dunbrec's): shown once on a vault made in this version; a vault that
  already existed counts as seen. Flag `tourSeen` in `config.json`; Options > Welcome tour turns it on/off or shows it
  now. Scene for screenshots: `--show tour` (`tour3` for the third card). Not tried by hand yet.
- User guide: `guide.rs` (Help > User guide, F1), in the style of Dunbrec's. Keep it, `docs.rs` and the
  README in step with behaviour changes. Dunbrec's tour is not ported.
- Dunbrec's guide/tour, updater and docs images are not ported (not in MimiDesktop).
- The 2.1.0 audit is worked through (its report is deleted): all High and Medium findings are fixed
  or accepted, and so are the Low ones (L8, a polling watcher, is a won't-fix: it needs `unsafe` or a
  new dependency). Left: coverage gate in CI, `cargo fuzz` targets, typed
  zeroizing secrets in place of `serde_json::Value` (full fix for M3), tests for the editor, options and
  list screens. Property tests: `crates/mimi-core/tests/properties.rs` (the encrypted-export one is
  `#[ignore]`d: slow) and in `mimi-app` (`Version::parse`, update URL and checksum checks).
- Dependencies are on their latest majors (egui/eframe 0.38, egui-phosphor 0.15, rfd 0.18, dirs 7,
  base64 0.23, and the crypto crates). `cargo deny` passes (chrono replaced by jiff, zip 9, MPL-2.0 allowed for option-ext only).

## Decisions (do not re-litigate)

- Local-first: the vault file is on the user's disk and users may pick dumb master passwords; that is
  accepted. A new master password is refused only if it is under 12 characters or plainly guessable
  (`password::guessable`: a short common-word list and simple patterns). No composition rules.
  Existing vaults always open.
- Anything that puts secrets outside the app in plain text (Export, Print) first asks for the master
  password again (`reauth.rs`; wrong tries count toward the lockout). Copy to the clipboard, Backup
  (encrypted) and Import do not ask.
- Clipboard (`clipboard.rs`): copies skip Windows history/cloud, are cleared after 30 s, on lock and
  on exit, and only if the clipboard still holds what Mimi put there.
- Saving re-reads the vault file first and refuses (`Error::ChangedOnDisk`) if it is not what Mimi
  last read or wrote. This catches changes while the app is open, not a rollback made while closed
  (not detectable without trusted storage). Change password removes `.v1.bak`; Delete Data
  overwrites and removes the vault, `.v1.bak` and `.tmp` (backup zips and config are left).
- Restore from backup always warns, then asks for the master password (`Action::Restore`), and
  writes the vault through a temp file. Choosing a network or cloud-synced data folder shows a warning.
  The printed page blanks itself after printing.
- Memory: secrets, editor and password forms zeroize on drop; egui's memory is cleared on lock and
  after password dialogs. Limits: pagefile, reallocation copies and same-user malware.
- Print window: needs the WebView2 runtime (part of Windows 11). Tests that open it:
  `cargo test -p mimi-app -- --ignored print_window` (the ignored clipboard test replaces the
  clipboard). `deny.toml` excepts four MPL-2.0 crates that only wry's Android-only dependency pulls in.
- Updates (Help > Check for updates, ported from Dunbrec): only on request, nothing sent but the name
  "Mimi". `SHA256SUMS.txt` must carry a valid minisign signature (`tools/sign-release.ps1`,
  see `docs/development.md`); a release is signed by the owner, who types the passphrase. **Not yet
  tried end to end:** needs a signed release, then an update from it to the next.
- Only one copy of Mimi may run (two would overwrite each other's changes to the vault).
- No system tray: MimiDesktop's tray logic is deliberately not ported.
- Files match MimiDesktop's byte for byte today (vault scrypt N is accepted up to 2^18). Own folder `%APPDATA%\Mimi`; no
  migration or search for Electron folders. MIT licence. egui.
- Deliberate differences from MimiDesktop: real error messages for non-password unlock errors;
  only wrong passwords count toward the lockout; changing the data location never overwrites a
  vault already in the target folder; import/export errors show on the vault screen; a Regenerate
  button in the generator; unbiased random generation; API key expiry is a validated YYYY-MM-DD
  text field; merging an import never trims a password or key (MimiDesktop does); the LastPass reader keeps spaces inside a quoted cell.

## Traps

- eframe does not call `ui` for a minimized or covered window, only `logic`. Locks, the clipboard
  clear and jobs belong in `MimiApp::background`; input there is stale while the window is hidden.
- Vault format 1 is backed up once to `vault.enc.v1.bak` and rewritten as format 2 on unlock.
- The AAD is `mimi-vault|2|scrypt|N|r|p|<salt b64>`; export files use PBKDF2 and no AAD.
- Export trims the password; import does not (as MimiDesktop).
- Key derivation (scrypt N=131072) runs on a thread (`job.rs`); the `Vault` is moved into it, so
  `MimiApp::vault` is an `Option`.
- egui tests need `textures_delta.clear()` after `run_ui` (see `dialog.rs` tests).
