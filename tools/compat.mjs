// Checks that Mimi and MimiDesktop (the Electron app) read each other's files.
//
//   node tools/compat.mjs make  <MimiDesktop folder> <output folder>
//       Uses MimiDesktop's own code to write a vault (format 2), an old vault (format 1), and
//       encrypted and plain exports. The core's tests read them (crates/mimi-core/tests/compat.rs).
//
//   node tools/compat.mjs check <MimiDesktop folder> <folder written by the Rust test>
//       Opens what Mimi wrote with MimiDesktop's own code.
//
// The passwords here are for test files only.

import { createRequire } from 'node:module';
import fs from 'node:fs';
import path from 'node:path';

const [, , mode, desktopDir, dir] = process.argv;
if (!mode || !desktopDir || !dir) {
  console.error('usage: node tools/compat.mjs make|check <MimiDesktop folder> <folder>');
  process.exit(2);
}
const require = createRequire(path.join(path.resolve(desktopDir), 'x.js'));
const VaultService = require(path.join(path.resolve(desktopDir), 'src/main/services/VaultService.js'));
const CryptoService = require(path.join(path.resolve(desktopDir), 'src/main/services/CryptoService.js'));

const MASTER = 'compat master pw ✓ 1';
const EXPORT_PW = 'export pw ✓';

if (mode === 'make') {
  fs.mkdirSync(dir, { recursive: true });

  // A format 2 vault with one of each kind, with characters that are not ASCII.
  const v2 = path.join(dir, 'vault-v2.enc');
  fs.rmSync(v2, { force: true });
  const vault = new VaultService(v2);
  await vault.unlock(MASTER);
  await vault.createSecret({ name: 'Gmail ✓', type: 'password', url: 'https://mail.example', username: 'me@example.com', password: 'p@ss wörd "q" \\ ✓', comments: 'line 1\nline 2' });
  await vault.createSecret({ name: 'A note', type: 'note', note: 'Dear diary,\n\ttoday… 😀' });
  await vault.createSecret({ name: 'OpenAI', type: 'apikey', key: 'sk-test-123', comments: 'prod', expiresOn: '2031-02-03' });
  vault.lock();

  // A format 1 vault, as the first versions wrote it: PBKDF2, no header data, flat secrets.
  const salt = CryptoService.generateSalt();
  const key = CryptoService.deriveKey(MASTER, salt);
  const payload = JSON.stringify({
    secrets: [
      { id: 'legacy-1', name: 'Old login', type: 'password', url: 'https://old.example', username: 'olduser', password: 'oldpw', comments: 'c', createdAt: 1000, updatedAt: 2000 },
      { id: 'legacy-2', name: 'Old note', type: 'note', note: 'old note text', createdAt: 1000, updatedAt: 2000 },
    ],
  });
  const data = CryptoService.encrypt(key, payload);
  fs.writeFileSync(path.join(dir, 'vault-v1.enc'), JSON.stringify({ version: 1, salt: salt.toString('base64'), data: data.toString('base64') }));

  // The same entries as an export, plain and encrypted, for each kind.
  const secrets = (await (async () => { await vault.unlock(MASTER); const s = vault.getSecrets(); vault.lock(); return s; })());
  const exportJson = (format, exportType, list, encrypted) => {
    const body = { format, exportType, serializationVersion: 1, exportedAt: new Date().toISOString(), _notice: 'n', [exportType]: list };
    const text = JSON.stringify(body, null, 2);
    if (!encrypted) return text;
    const s = CryptoService.generateSalt();
    const k = CryptoService.deriveKey(EXPORT_PW, s);
    const enc = CryptoService.encrypt(k, text);
    return JSON.stringify({ format, exportType, serializationVersion: 1, encrypted: true, salt_b64: s.toString('base64'), data_b64: enc.toString('base64') }, null, 2);
  };
  const logins = secrets.filter((s) => s.type === 'password').map((s) => ({ name: s.name, url: s.data.url, username: s.data.username, password_b64: Buffer.from(s.data.password, 'utf8').toString('base64'), comments: s.data.comments }));
  const keys = secrets.filter((s) => s.type === 'apikey').map((s) => ({ name: s.name, key_b64: Buffer.from(s.data.key, 'utf8').toString('base64'), comments: s.data.comments, expiresOn: s.data.expiresOn }));
  fs.writeFileSync(path.join(dir, 'logins-plain.json'), exportJson('mimi-logins-export', 'logins', logins, false));
  fs.writeFileSync(path.join(dir, 'logins-encrypted.json'), exportJson('mimi-logins-export', 'logins', logins, true));
  fs.writeFileSync(path.join(dir, 'apikeys-encrypted.json'), exportJson('mimi-api-keys-export', 'apiKeys', keys, true));
  console.log('written to', dir);
} else if (mode === 'check') {
  let failures = 0;
  const expect = (cond, what) => { console.log(cond ? 'ok  ' : 'FAIL', what); if (!cond) failures++; };

  // The vault Mimi wrote opens with MimiDesktop, with the same secrets.
  const vaultPath = path.join(dir, 'vault.enc');
  const vault = new VaultService(vaultPath);
  const result = await vault.unlock(MASTER);
  expect(result.created === false, 'MimiDesktop opens the vault Mimi wrote');
  const secrets = vault.getSecrets();
  expect(secrets.length === 3, 'it holds the three secrets');
  const login = secrets.find((s) => s.type === 'password');
  expect(login?.name === 'Mail ✓' && login.data.password === 'p@ss wörd "q" \\ ✓' && login.data.comments === 'a\nb', 'login fields are intact');
  expect(secrets.find((s) => s.type === 'apikey')?.data.expiresOn === '2031-02-03', 'API key expiry is intact');
  expect(vault.getVaultDataFileSerializationVersion() === 2, 'serialization version 2');
  // A change made by MimiDesktop is written back and still opens.
  await vault.createSecret({ name: 'Added by Desktop', type: 'note', note: 'x' });
  await vault.changeMasterPassword(MASTER, 'changed master pw 2!');
  vault.lock();
  const again = new VaultService(vaultPath);
  await again.unlock('changed master pw 2!');
  expect(again.getSecrets().length === 4, 'MimiDesktop can change the master password of a Mimi vault');

  // The export Mimi wrote opens with MimiDesktop's own export reader.
  const text = fs.readFileSync(path.join(dir, 'export-encrypted.json'), 'utf8');
  const wrapped = JSON.parse(text);
  const k = CryptoService.deriveKey(EXPORT_PW, Buffer.from(wrapped.salt_b64, 'base64'));
  const inner = JSON.parse(CryptoService.decrypt(k, Buffer.from(wrapped.data_b64, 'base64')));
  expect(inner.format === 'mimi-logins-export' && inner.logins.length === 1, 'MimiDesktop decrypts the export Mimi wrote');
  expect(Buffer.from(inner.logins[0].password_b64, 'base64').toString('utf8') === 'p@ss wörd "q" \\ ✓', 'the exported password is intact');

  // The backup zip Mimi wrote is read with MimiDesktop's backup reader.
  const { readBackupArchive } = require(path.join(path.resolve(desktopDir), 'src/main/services/backupArchive.js'));
  const backup = await readBackupArchive(path.join(dir, 'backup.zip'));
  expect(backup.vault?.length > 0 && backup.config?.toString().includes('"theme"'), 'MimiDesktop reads the backup zip Mimi wrote');
  process.exit(failures ? 1 : 0);
} else {
  console.error('unknown mode', mode);
  process.exit(2);
}
