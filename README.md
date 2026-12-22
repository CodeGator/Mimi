# Mimi

Mimi is a small, local, encrypted vault for your logins, secure notes and API keys, a desktop
application for Windows. Everything lives in one encrypted file on your own computer, protected by
one master password. There is no account, and the only network use is the update check you start yourself.

It is the Rust rewrite of MimiDesktop and reads and writes the same files.

![The logins list](docs/images/logins.png)

## Features

- **Logins, notes and API keys**, with search, sorting and paging.
- **Strong encryption**: AES-256-GCM, with the key derived from your master password by scrypt.
- **Password generator** and strength meter.
- **API key expiry** warnings.
- **Import and export** (JSON, optionally password-protected), and **LastPass CSV** import.
- **Backup and restore** as a zip, and a data location you choose.
- **Locks itself** after inactivity, on minimize, and after repeated wrong passwords.
- **Welcome tour** of the window the first time, which can be turned off or shown again in Options.
- **Compatible with MimiDesktop**: vault, export and backup files are interchangeable.

## Building

```sh
cargo run --release -p mimi-app
```

`mimi --data <folder>` uses another folder for its settings and vault. See
[docs/development.md](docs/development.md) for the rest.

## Licence

[MIT](LICENSE).
