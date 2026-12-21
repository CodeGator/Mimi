# Roadmap

The one place for features and future work. Being listed here does not mean it is agreed.

- [ ] Focus the running window when a second copy is started.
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
