# Design: browser autofill (Chrome and Edge)

Status: **agreed to explore, nothing built.** Written first so the threat model comes before the code.
Nothing here changes the vault format.

## Goal

Click a field on a login page, confirm in Mimi, and the username and password for that site are filled.
Mimi stays the only holder of the vault; the browser gets one login at a time, and only after the user
says yes.

## Parts

```
Chrome page ── content script ── extension service worker ══ native messaging ══ mimi-host ══ pipe ══ Mimi
```

1. **Extension** (Manifest V3, plain JavaScript, no build step, no third-party code). A content script finds
   login forms and fills them; the service worker talks to the helper with `chrome.runtime.connectNative`.
2. **`mimi-host`** (a second binary in this workspace, `crates/mimi-host`). Chrome starts it and speaks to it
   on stdin/stdout (4-byte length, then JSON). It only relays to Mimi over the pipe. It holds no vault, no key
   and no password beyond the message in transit, and it zeroizes what it handled.
3. **Mimi** listens on a per-user named pipe (`interprocess` crate: a safe API, so the workspace keeps
   `forbid(unsafe_code)`). It matches, asks the user, and answers.

## Rules (CLAUDE.md allows this channel: the owner agreed)

- A secret goes to the browser only when the user confirms **in the Mimi window** for that request. Fill is
  never automatic, never on page load, never for a locked vault.
- One login per answer. There is no list, search or "get all" in the protocol.
- The browser never unlocks the vault. A locked vault answers `locked`; Mimi may come forward so the user can
  unlock and retry.
- Nothing is logged: no passwords, and no URLs in error text.

## Matching (the anti-phishing part)

- The extension sends the page's **origin** (scheme, host, port) as the browser reports it, from the
  top-level frame the user clicked in. Mimi, not the extension, decides what matches.
- Only `https` (and `http://localhost` / `127.0.0.1` for development). A login matches only when its saved
  address has **the same host** (case-insensitive, ignoring port, a trailing dot and a leading `www.`). The
  scheme of the saved address is not compared, so an old `http://` address fits the site's `https` page. Any
  other subdomain, a parent domain and a lookalike (`paypa1.com`, `paypal.com.evil.example`) are different
  sites. This is stricter than "same site" and needs no public-suffix list. (Relaxed in 2.3.0 from exactly
  the same host and scheme; matching any subdomain would be a further decision.)
- No filling inside cross-origin iframes.
- If several logins match, the user picks in Mimi.
- A login with no URL never matches.

## Pairing and who may ask

- `mimi-host`'s manifest lists exactly one extension in `allowed_origins`, so Chrome refuses any other.
- Chrome passes the caller's origin to the helper, but a local program can start `mimi-host` or open the pipe
  itself. So the first request from a new client needs a **pairing**: Mimi shows a one-time code, the user
  types it in the extension, and the pairing (a random client secret, stored by the extension and hashed in
  `config.json`) is kept until the user revokes it in Options. Requests without it are refused.
- The pipe is created with an access list for the current user only (SDDL `D:P(A;;GA;;;OW)`).
- Same-user malware that can read the extension's storage could still ask, but a fill still needs the
  confirmation in Mimi. That is the residual risk; the guide must say so.

## Is the server really Mimi? (done)

Pipe names are machine-wide and can be listed, so another program could create Mimi's pipe first and
answer the helper with a fake login. Defence: Mimi keeps a random 256-bit key in `autofill.key` in its own
folder (`%APPDATA%\Mimi`, readable only by the user). The helper opens every connection with `hello` and a
fresh nonce; the server must answer with HMAC-SHA256 of it under the key (checked in constant time). A
server that cannot is told nothing: the request is not sent. Mimi, if the name is already taken, reports
that and does not listen. A program running as the same user can read the key and is outside this.
`MIMI_AUTOFILL_KEY_DIR` moves the key folder, for tests and `tools/autofill-try.cmd`.

## Protocol (draft)

Request (extension to Mimi): `{ "v": 1, "id": "<random>", "type": "find", "origin": "https://example.com" }`
Answer: `{ "id": ..., "status": "ok", "username": "...", "password": "..." }`, or
`status`: `locked`, `declined`, `no_match`, `not_paired`, `busy`, `error`.
`pair`: `{ "type": "pair", "code": "123456" }`. Mimi allows one request in flight and a request every few
seconds, and ends after a few wrong pairing codes, as the lockout does.

## Mimi side

- A pipe thread (like `instance.rs`'s) hands requests to `MimiApp`, which handles them in `background`.
- A confirmation window: site, the login (name and username, never the password), Allow once or Decline.
  Declined, or ignored for 30 seconds, answers `declined`.
- Options: "Browser autofill" on/off (off by default), paired browsers and Revoke.
- The password is zeroized after sending. Locking the vault or turning autofill off drops pending requests.

## Install and registration

- Chrome finds the helper through `HKCU\Software\Google\Chrome\NativeMessagingHosts\com.codegator.mimi`,
  whose default value is the path of a manifest JSON beside `mimi-host.exe`. Written when the user turns
  autofill on in Options (and removed when off), not by an installer, so the MSI needs no change at first.
- For development the extension is loaded unpacked, with a `key` in its manifest so its ID is fixed.
- Chrome Web Store and Edge Add-ons publication, and Firefox, are later.

## Status

Built and working end to end (Chrome, unpacked extension):

1. `mimi-host` relay and Mimi's pipe; the helper checks that the server holds Mimi's key.
2. The extension finds a login form and fills it, from the toolbar popup (`activeTab`) or from a small
   Mimi button that a content script (`content.js`, top frame of https pages and localhost only) shows inside a
   focused password field or the user name field before it. The script only looks at the fields; a trusted click
   on the button messages the service worker (`background.js`), which takes the origin from the tab, asks Mimi
   and returns the answer. This covers sign-in pop-ups that do not change the address, and sites that ask for the user name on a
   page of its own (a lone email or user name field, with no password field on the page, fills the user name only;
   the password is filled on the next page with the button there). Cost: the extension now
   asks for access to all https sites (the browser says so on install).
3. Exact-host matching in the unlocked vault; a Mimi dialog the user answers (Enter does not press Fill);
   pairing with a six-digit code (two minutes, five wrong tries); Options > Browser autofill turns it on or
   off (off by default), lists paired browsers and revokes them. Turning it on opens the pipe and writes
   Chrome's registration (a manifest in Mimi's folder and one `HKCU` value); off removes both. The helper
   `mimi-host.exe` and the `extension` folder ship beside `mimi.exe` in the installer and the portable zip;
   Options has an "Open the extension folder" button (for Chrome's Load unpacked).

Edge uses the same extension and the same helper: Mimi writes the helper's registration for both (`HKCU\Software\Google\Chrome\...` and `...\Microsoft\Edge\...`), and the extension keeps its ID in Edge because of the pinned `key`. Each browser is paired on its own. Still to do: guide and security-note review, Firefox, the Chrome Web Store and Edge Add-ons (then the extension's ID
in `EXTENSION_IDS` changes), and the open questions below.

Uninstall: the MSI removes Chrome's `HKCU` value for the person who uninstalls (`RemoveRegistryKey` in
`installer/mimi.wxs`). An update removes it too, and Mimi writes it again the next time it starts with autofill
on. The manifest file stays in Mimi's data folder, with the rest of the user's files. Another Windows user's
value is not reachable by the installer and stays until that user turns autofill off or on again.

## Trying it

`tools\autofill-try.cmd` builds, makes a scratch vault (master password `demo master password`, with two
logins for the test page), turns autofill on in its settings, registers the helper through a wrapper that
keeps the key in `target\autofill-dev` (so nothing is written to the real `%APPDATA%\Mimi`, and Options does
not touch Chrome's registration in such a run), and starts Mimi. `tools\autofill-testpage.cmd` serves
`http://localhost:8765/login.html`. Load `extension/` unpacked in `chrome://extensions`, click its icon, pair
(Options > Browser autofill > Pair a browser), then fill. `tools\autofill-undo.cmd` undoes the registration.

## Open

- Pipe access (checked in `interprocess` 2.4.11, licence 0BSD OR Apache-2.0): its safe
  `SecurityDescriptor::deserialize` takes an SDDL text, so no `unsafe` is needed. Use `D:P(A;;GA;;;OW)`
  (owner only; the default pipe access also lets Everyone read). Still to confirm on a real run that a
  second user and a non-elevated process of another user are refused.
- Matching is by host, apart from a leading `www.` (no public-suffix list): `login.example.com` and
  `example.com` are different sites. Revisit if that is a nuisance.
- The in-page button is not tried by hand yet (sites with the login in an iframe, or in a shadow root, are not seen).
