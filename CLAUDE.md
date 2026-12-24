# Mimi: instructions for Claude

Read `HANDOFF.md` before working here (status, decisions, traps) and `docs/development.md` (how the
code works). This file holds the rules that must never be missed, above all how to release.

## Always

- **Build on the current version branch** (`2.0.0` and so on). Make no feature branches and
  suggest none. New *version* branches are made only by a release (below).
- **Version branches stay separate.** Never merge, or suggest merging, an older version branch
  into a newer one.
- **Files written by Mimi 2.x must keep opening:** the vault (`vault.enc`, formats 1 and 2), export
  files, backup zips and `config.json`. MimiDesktop compatibility is no longer a goal, but never
  change a byte-level detail (KDF parameters, AAD, field names, JSON key order), or make a feature
  that an existing file cannot be upgraded to, without asking the owner first, and run
  `cargo test -p mimi-core`. The fixtures in `crates/mimi-core/tests/fixtures` (made by
  MimiDesktop's code) are regression files: never regenerate them to make a test pass.
- **Never run, test or experiment against the owner's real vaults** (MimiDesktop's or Mimi's own).
  Tests and screenshots use scratch folders under `target/` or the temp folder only;
  test runs of the app use `--data <scratch folder>`.
- **Mimi finds and migrates nothing.** Its own folder is `%APPDATA%\Mimi`; the data location is
  configurable. No code that looks for MimiDesktop's or any other app's folders.
- **Secrets never leave the process unencrypted** except by the user's explicit action (copy,
  export, print: the last two ask for the master password first, see `reauth.rs`; and, once built, browser autofill: one login to the paired extension, only after the user confirms it in Mimi, see `docs/autofill.md`). Never log them, put them in error text, or send them to a network. (The only network use is the
  user-started update check and download, `updates.rs`: it sends nothing but the name "Mimi".)
  Passwords handled in code are `zeroize`d when done.
- **No `unsafe`** (forbidden by the workspace lints). Keep `cargo clippy -- -D warnings` clean.
- **Stage files by name** (`git add <paths>`), never `git add -A`. Check `git status -s` first and
  leave untracked files you did not make alone.
- **Don't offer to push**, or say how many commits the branch is ahead. Push only when asked (a
  release is asked for as a whole, below).
- **The handoff stays short:** current status, open work, standing decisions, serious traps;
  replace lines rather than adding sections. The README stays a summary; how-to goes in the in-app
  guide (`guide.rs`), kept in step with what it describes.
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

## "Release to GitHub"

Means every step below, in order, **without stopping to ask in between**, and without asking for
the next version number. The one planned stop is the signing in step 4: only the owner can type the
key's passphrase. Otherwise stop only if a step fails, and say which. A release is not done until it
is published and the next branch exists (an unpublished draft is not a release). The steps:

1. **Check.** The tree is clean but for what is meant to go. `cargo fmt --all --check`,
   `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass.
   `RUST_VERSION` in both workflows matches `rustc --version` (raise it if not).
2. **Merge the version branch into `main`** and push it as the release:
   `git switch main`, `git pull --ff-only`, `git merge --ff-only <version>`, `git push origin
   main`, then `git push origin main:release`. `main` is kept linear. If GitHub reports that a
   rule was bypassed, that is expected. This starts the **Release** workflow
   (`.github/workflows/release.yml`: checks, MSI installer, portable zip, `SHA256SUMS.txt`, a
   *draft* release `Mimi v<version>`).
3. **Wait for both workflows** (`gh run list`, `gh run watch <id>`): the **Release** build and the
   separate **Check** workflow on `main` (which includes `cargo deny`). A dependency job can fail
   on a withdrawn crate or a new advisory while the release build passes, so look at both.
4. **Signing stop.** Updates are installed only if `SHA256SUMS.txt` carries a valid minisign
   signature (`docs/development.md`). Ask the owner to run `./tools/sign-release.ps1` in a terminal
   at the repo root (minisign on PATH: `$env:Path += ";$env:LOCALAPPDATA\Microsoft\WinGet\Packages\jedisct1.minisign_Microsoft.Winget.Source_8wekyb3d8bbwe\minisign-win64\x86_64"`).
   It checks the draft's files, asks for the passphrase, signs, verifies against the key in the
   repo and uploads `SHA256SUMS.txt.minisig`. Never ask for the passphrase, never put the key in CI
   or the repo. Wait until the owner says it is done, then confirm `gh release view v<version>
   --json assets` lists `SHA256SUMS.txt.minisig`. Re-running the workflow on a draft deletes the
   signature, so sign again after any rebuild.
   Then **check the draft's assets and checksums** (`Mimi-<version>-x64.msi`, the portable zip and
   `SHA256SUMS.txt`): download them into a new, empty folder under `target/` and run
   `sha256sum -c SHA256SUMS.txt` there. Don't run what was downloaded; delete that folder once
   the check has passed. Installed copies update
   themselves from these (`updates.rs`): the tag must be `v<version>` and the installer's name and
   its line in `SHA256SUMS.txt` must keep this form.
5. **Publish it:** `gh release edit v<version> --draft=false --latest`. Check the tag
   `v<version>` is on the pushed commit. A published release and its tag can't be changed; if
   something is wrong, raise the version.
6. **Start the next version branch** from `main`: `git switch -c <next> main`, where `<next>` is
   the next minor number unless told otherwise. As its first commit, bump the version without
   asking: `version` under `[workspace.package]` in `Cargo.toml`, `Cargo.lock` (cargo updates it
   on build; check with `cargo metadata --locked`) and the version and branch sentences at the top
   of `HANDOFF.md`. Stage those files by name and **commit** as "Start X.Y.Z: bump the version",
   then **push the branch to GitHub** (`git push -u origin <next>`). The release is not done until
   the bump commit is on GitHub: check with `git status -sb` that the branch is not ahead of
   `origin/<next>`. The release workflow refuses to build while `Cargo.toml` matches a published
   release.
7. **Move open pull requests** to the new branch: `gh pr list`, then `gh pr edit <number> --base
   <next>` for each (contributors open them against the current version branch; Dependabot's come
   to `main`).
8. **Delete the old version branch**, locally and on GitHub; both are part of the release. Only if
   no open pull request targets it and all its commits are in `main` (`git branch --merged main`).
   If GitHub refuses because a ruleset forbids deleting branches (`gh api
   repos/CodeGator/Mimi/rulesets`), add that one branch to the ruleset's exclusions
   (`conditions.ref_name.exclude`, with `gh api -X PUT repos/CodeGator/Mimi/rulesets/<id>`),
   delete it (`git push origin --delete <old>`), and **remove the exclusion again, even if
   deleting failed**. If the permission system denies editing the exclusions, don't work around
   it: do everything else, then tell the user and ask them to say "try again", warning them to
   answer yes to the prompt.
9. **Report** what was published (the link), the checksum and workflow results, which branch is
   current, that the version-bump commit was pushed, and anything left undone.
