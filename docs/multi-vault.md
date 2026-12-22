# Design: several vaults open at once

Status: **idea, not agreed, not scheduled.** Written down so the thinking is not lost. Nothing here
changes the vault format.

## Why

One person, several contexts: personal, work, church, and so on. Separate vaults give separate master
passwords, a vault that can stay locked while another is used, and a vault that can be shared on its own.
Moving a secret from one vault to another needs **both open at once**, so a switcher that locks on every
switch is not enough.

## Today

- A vault is a folder holding `vault.enc`. `config.json` has one `dataPath` naming the folder
  (`AppFolder::vault_path`).
- `MimiApp` owns one `Vault`, one `has_vault`, one `Lockout`, and the per-vault screen state (`tab`,
  `lists`, `editor`, the flows, `error`, `backup_status`).
- Changing the data location and restoring a backup both end in `reopen_vault()`.
- The menu has File (Lock, Unlock, Exit) and Help; the unlock screen assumes one vault.

## Model

- A vault stays a folder holding `vault.enc`. Two vaults cannot share a folder.
- `config.json` gets a `vaults` list of `{ name, path }` (and optionally a colour). `dataPath` stays and
  means the vault opened at start, so MimiDesktop still sees a valid single-vault config. Unknown keys
  already survive a save. Names live in the config, not the vault, so a name needs no unlock.
- The list holds only what the user added. Mimi scans and finds nothing.
- `MimiApp` owns a list of **vault sessions**. A `VaultSession` takes the per-vault fields (`vault`, `job`,
  `has_vault`, the unlock form, `tab`, `lists`, search text, `editor`, `delete`, `change_password`, `reauth`,
  `export` and the other flows, `error`, `backup_status`). Global: `config`, `folder`, `lockout`, the
  clipboard, tour, updater, about, guide, print server.
- Extracting the session is the main cost: `app.rs` and `flows.rs` read `self.vault` and `self.lists`
  throughout. Do it first with one session and no visible change, so the existing tests prove it.

## Moving and copying secrets

- Context menu or button on a secret (also on a multi-selection): "Move to" and "Copy to" a vault that is
  currently unlocked. The source vault is never offered.
- Order: write and save the target first; only then delete from the source and save it. The two files
  cannot be saved atomically, so a crash or failed save between them leaves a duplicate, never a loss. The
  result message says exactly what happened.
- Always confirm, naming both vaults ("Move 3 logins from *X* to *Y*?"): moving into a less protected
  vault is the real risk. Possibly a "don't ask again for this pair" box.
- No master-password re-check: nothing leaves the process (see `reauth.rs`).
- New ids in the target. Reuse the import conflict logic (`merge.rs`: keep both, replace, skip).

## UI

- First version: a **vault strip**, a row of tabs under the menu, one per vault, and a "+" to add or create
  one. A locked tab shows a lock badge and, when opened, that vault's unlock screen. An unlocked tab shows
  that vault's Logins, API keys and Notes. Each tab has its own lock button; File has "Lock all".
- Name and an optional accent colour per vault, so the moon-mission vault cannot be mistaken for the
  personal one, especially before copying a password.
- Dangerous dialogs and reauth prompts name the vault ("Delete ALL data for *Church*?").
- Options gets a "Vaults" card: rename, colour, remove from list (never deletes a file, and says so), show
  in folder, move folder (today's "Data location" code, scoped to one vault, still never overwriting a
  vault in the target folder).
- Window title may show the vault name: a setting, off by default, since a title is visible on a shared
  screen.
- Later, only if the strip is awkward for moving things: split view, two vaults side by side.
- Also update: the welcome tour (menu spot), `guide.rs`, the README, screenshot scenes.

## Security

- **Several decrypted vaults in one process** is a wider exposure than today. Each session zeroizes on lock
  and drop.
- **Lockout** stays global, so switching vaults cannot get round the five-attempt limit.
- **Idle lock:** one shared timer locks every vault; manual lock per vault. (A timer per vault is the
  alternative; more complex.)
- **Background locks** in `MimiApp::background` must loop over every session. The hidden-window trap in
  the handoff applies to each.
- **Clipboard:** one slot, so it must remember which session the copy came from. Locking vault B must not
  clear what was copied from vault A; locking A clears it.
- **Jobs:** key derivation moves a session's `Vault` into a thread, so `job` belongs to the session and two
  vaults can unlock at once.
- **Print and export** act on one session, and the reauth prompt names it.
- **Backup zip** covers the active vault only. Restore takes `dataPath` from the zip's config and must not
  overwrite the vault list.
- **Recovery key** (see the roadmap) is per vault; its ID check ("this key is for a different vault")
  matters more here.
- Per-vault versus global: `Lockout`, idle minutes, theme and `tourSeen` are global; Delete Data, Change
  password and recovery are per vault.

## Traps

- State left over from another vault: `lists`, `tab`, `copied`, `editor`, search text.
- `ChangedOnDisk` is tracked per `Vault` object, so a session keeps its own; never share one.
- The same folder added twice: reject with `same_directory` (it ignores case on Windows).
- Network or cloud-synced folders: run the existing `looks_shared` warning for every added vault.
- A missing folder: say "This vault's folder can't be found" and offer Remove or Locate; never an error
  screen.

## Phases

1. Core: the `vaults` list in `config.rs`, migration from a lone `dataPath`, tests (unknown keys survive,
   an old config loads, a missing folder is a state and not an error).
2. Extract `VaultSession`. One session, no visible change, all tests passing. The risky step.
3. Many sessions and the vault strip: add, create, remove, unlock and lock per tab, Lock all, shared idle
   lock, clipboard owner.
4. Move and copy between vaults, with tests for a failed target save and a failed source save.
5. Options card, per-vault wording, colours, the window title setting.
6. Tour, guide, README, screenshot scenes, and a hand test on two scratch vaults under `target/`.

Rough size: 1,500 to 2,200 lines, mostly phase 2 and the strip.

## Open decisions

- Strip first, split view later (recommended), or side by side from the start?
- Shared idle timer (recommended) or one per vault?
- Confirm every move, with a per-pair "don't ask again" (recommended)?
- Keep a vault as a folder holding `vault.enc` (recommended), or allow any file name?
