# Roadmap

The one place for features and future work. Being listed here does not mean it is agreed.

- [x] Focus the running window when a second copy is started.
- [ ] Print without going through the browser (the page is no longer written to disk, but the browser still sees it).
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
  - Not in the backup zip (re-create after a restore on another PC).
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

## Ideas (brainstormed, not agreed)

No vault format change:

- [ ] Password health report: reused, weak, old and expiring passwords, with counts. Offline, on data
  already in memory; reuses `password.rs` and the expiry logic.
- [ ] More import formats: Bitwarden, KeePass CSV, 1Password, Chrome/Edge CSV. Each is a small parser in
  `mimi-core` with fixtures.
- [ ] Automatic encrypted backups (scheduled or on lock) with a retention count, and a "verify backup"
  button that opens a zip and checks it decrypts.
- [ ] Configurable idle auto-lock timeout, and optionally lock when the Windows session locks. Belongs
  in `MimiApp::background`.
- [ ] Search and organization: saved filters, favourites, sort options, keyboard shortcuts for copy
  username and copy password (check what the UI already has first).

Need a compatibility decision first (new entry fields):

- [ ] Tags, folders, notes, attachments, password history, TOTP codes. First find out whether
  MimiDesktop keeps unknown JSON fields on a round trip. If it drops them, a vault opened there loses
  data silently. Options: end MimiDesktop compatibility at 2.x, or keep the extras in a sidecar file.
  - TOTP (offline, HMAC-SHA1 over a time counter) is the standout; it would follow the same copy and
    clipboard rules.

Larger bets:

- [ ] Browser autofill through a native-messaging host and a small extension. Biggest usability gain and
  biggest security surface; needs its own threat model.
- [ ] Portable mode: a flag or marker file keeps the data folder beside the exe (`--data` exists).
- [ ] Linux and macOS builds. The clipboard-history exclusion, the instance lock and the print server
  each need a per-platform path.
- [ ] Command-line helper (`mimi get <name>`) that asks for the master password. Another place secrets
  could leak.

Housekeeping:

- [ ] Try the first real update end to end (needs a published release with the MSI and
  `SHA256SUMS.txt`).
- [ ] Code-sign the MSI to avoid SmartScreen warnings.
- [ ] Accessibility pass (screen-reader support in egui is limited; research first).
