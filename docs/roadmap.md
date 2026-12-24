# Roadmap

The one place for features and future work. Being listed here does not mean it is agreed.

- [x] Focus the running window when a second copy is started.
- [x] Print without going through the browser: a print window inside Mimi (WebView2) shows the page from memory.
- [ ] Recovery key, for a forgotten master password. There is no way to recover a vault without
  the password or a key, and a back door is not an option, so this would be opt-in and kept by the
  user:
  - Options: "Create recovery key" makes a random 256-bit key, shown once (text, maybe a Print
    button that goes through the one-time local page and the password re-check).
  - A small `recovery.enc` beside the vault holds the master password encrypted under that key. The
    vault format does not change, so MimiDesktop compatibility is kept.
  - Unlock screen: "Recover with key" decrypts it, unlocks, and makes the user set a new password.
  - Mimi refreshes `recovery.enc` whenever the master password changes; a stale file (password
    changed in MimiDesktop) must fail with a clear message.
  - Not in the backup zip, and the key itself is never bundled with anything. A `recovery.enc`
    inside the zip would be locked behind the very password that was forgotten, and a stale one
    could mislead. After a restore, recovery is simply "not set up" until the user makes a new key.
  - After a restore, Mimi shows a one-time message: "Recovery key not set up for this vault. Create
    one?", with a button to the Options screen where the key is made. Options also says "Recovery
    key: not set up" for any vault without one.
  - The key is tied to one vault, but labelled so mix-ups are caught: it is written as
    `ID-XXXX-XXXX-...`, where the ID is a few characters derived from the key (they reveal nothing
    useful). `recovery.enc` stores the same ID and a random vault ID (in that file, not in the
    vault, so the vault format is unchanged). Entering a key checks the ID first and says "This key
    is for a different vault" instead of just failing. Printed or text output also shows the data
    folder name and the date the key was made.
  - The key plus the file opens the vault, so the user has to store the key apart from the PC. Say
    plainly that losing both the password and the key still loses the vault.
  - Open: text only, or also print.
- [ ] Unlock with a passkey (Windows Hello or a security key), as a second way in beside the master
  password. Not for storing website passkeys.
  - The passkey's secret (PRF / `hmac-secret`) encrypts the vault key into `passkey.json` in
    `%APPDATA%\Mimi`, not beside the vault. The vault format does not change.
  - First a throwaway trial: does Windows Hello give that secret to an unpackaged app? Reports
    differ. If not, security keys only, or drop it.
  - Calling Windows needs `unsafe`: proposed in one small crate (`mimi-passkey`) only. Not agreed.
  - Export, Print and Restore still ask for the master password. Changing the password, Delete Data,
    Restore and a new data location remove or invalidate the file.
  - Risks to state in the guide: the Hello PIN can then open the vault, and malware running as the
    user could probably show a matching prompt.
  - Open: which release (proposed 2.2.0, after 2.1.0).
- [ ] Several vaults open at once (personal, work, church), with move and copy of secrets between them.
  Design only, not scheduled: see [multi-vault.md](multi-vault.md).

## Ideas (brainstormed, not agreed)

No vault format change:

- [x] Password health report (Health tab): reused, weak, old and expiring, with counts, from data in memory
  (`health.rs` in `mimi-core`).
- [ ] More import formats: Bitwarden, KeePass CSV, 1Password, Chrome/Edge CSV. Each is a small parser in
  `mimi-core` with fixtures.
- [ ] Automatic encrypted backups (scheduled or on lock) with a retention count, and a "verify backup"
  button that opens a zip and checks it decrypts.
- [ ] Lock when the Windows session locks (Win+L, user switch), as an option under Inactivity. The idle
  timeout and lock-on-minimize exist already. Detecting it needs two Win32 calls (register for session
  change on a hidden window), which means `unsafe` code that is Windows-specific (behind
  `cfg(windows)`, with a no-op elsewhere): proposed in one small crate (`mimi-winsession`), the only
  place `unsafe` would be allowed. Needs the owner's agreement first; not agreed.
- [ ] Search and organization: saved filters, favourites, sort options, keyboard shortcuts for copy
  username and copy password (check what the UI already has first).

New entry fields (MimiDesktop compatibility no longer matters; current 2.x vaults must still open):

- [ ] Tags, folders, notes, attachments, password history, TOTP codes. Needs a vault format step that
  older 2.x vaults can be upgraded to without loss, and that is agreed first.
  - TOTP (offline, HMAC-SHA1 over a time counter) is the standout; it would follow the same copy and
    clipboard rules.

Larger bets:

- [ ] Browser autofill through a native-messaging host and a small extension (Chrome first). Built for
  Chrome with an unpacked extension (pairing, confirmation in Mimi, Options). Left: Chrome Web Store, Edge,
  Firefox, uninstall cleanup. Design and threat model: `docs/autofill.md`.
- [ ] Portable mode: a flag or marker file keeps the data folder beside the exe (`--data` exists).
- [ ] Linux and macOS builds. The clipboard-history exclusion, the instance lock and the print window
  (WebView2) each need a per-platform path.
- [ ] Command-line helper (`mimi get <name>`) that asks for the master password. Another place secrets
  could leak.

Housekeeping:

- [ ] Try the first real update end to end (needs a published release with the MSI and
  `SHA256SUMS.txt`).
- [ ] Authenticode-sign the MSI to avoid SmartScreen warnings.
- [ ] Accessibility pass (screen-reader support in egui is limited; research first).
