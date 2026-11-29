import test from 'node:test';
import assert from 'node:assert/strict';
import { createHash, generateKeyPairSync } from 'node:crypto';
import { mkdtemp, writeFile, readFile, mkdir, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { checkedVersion, candidateName, checkHeader, prepareChecksums } from '../scripts/release-build.mjs';
import { buildManifest, rawPublicKey, signManifest } from '../scripts/release-signing.mjs';

function linuxHeader() {
  const bytes = Buffer.alloc(64);
  Buffer.from([0x7f, 0x45, 0x4c, 0x46, 2, 1, 1, 0, 0x41, 0x49, 2]).copy(bytes);
  bytes.writeUInt16LE(62, 18);
  return bytes;
}

function windowsHeader() {
  const bytes = Buffer.alloc(256);
  bytes.writeUInt16LE(0x5a4d, 0);
  bytes.writeUInt32LE(128, 60);
  bytes.writeUInt32LE(0x4550, 128);
  bytes.writeUInt16LE(0x8664, 132);
  bytes.writeUInt16LE(0x20b, 152);
  return bytes;
}

test('release names and versions match across metadata and supported tags', () => {
  assert.equal(checkedVersion(['1.0.0', '1.0.0'], 'refs/tags/v1.0.0'), '1.0.0');
  assert.equal(candidateName('1.0.0-alpha.1', 'linux-x86_64'), 'certtally-1.0.0-alpha.1-linux-x86_64.AppImage');
  assert.equal(candidateName('1.0.0', 'windows-x86_64'), 'certtally-1.0.0-windows-x86_64.exe');
  for (const invalid of ['01.0.0', '1.0.0\n', '../1.0.0', '4294967296.0.0', '1.0.0+build']) assert.throws(() => checkedVersion([invalid]));
  assert.throws(() => checkedVersion(['1.0.0', '1.0.1']));
  assert.throws(() => checkedVersion(['1.0.0'], 'refs/tags/v1.0.1'));
  for (const channel of ['alpha', 'beta', 'rc']) {
    const version = `1.0.0-${channel}.1`;
    assert.equal(checkedVersion([version, version], `refs/tags/v${version}`), version);
    assert.throws(() => checkedVersion([version], 'refs/tags/v1.0.0'));
    assert.throws(() => checkedVersion([version], `refs/tags/v1.0.0-${channel}.2`));
  }
  assert.throws(() => candidateName('1.0.0', 'linux-aarch64'));
});

test('candidate header checks reject wrong formats and architectures', () => {
  assert.doesNotThrow(() => checkHeader(linuxHeader(), 'linux-x86_64'));
  assert.doesNotThrow(() => checkHeader(windowsHeader(), 'windows-x86_64'));
  assert.throws(() => checkHeader(linuxHeader(), 'windows-x86_64'));
  assert.throws(() => checkHeader(windowsHeader(), 'linux-x86_64'));
  const elf = linuxHeader(); elf.writeUInt16LE(183, 18);
  const pe = windowsHeader(); pe.writeUInt16LE(0xaa64, 132);
  assert.throws(() => checkHeader(elf, 'linux-x86_64'));
  assert.throws(() => checkHeader(pe, 'windows-x86_64'));
  pe.writeUInt32LE(0xffffffff, 60);
  assert.throws(() => checkHeader(pe, 'windows-x86_64'));
});

test('release preparation requires signed exact artifacts and preserves existing checksum files', async () => {
  const directory = await mkdtemp(join(tmpdir(), 'ct-release-build-'));
  try {
    const tag = 'v1.0.0-alpha.1';
    const linux = candidateName('1.0.0-alpha.1', 'linux-x86_64');
    const windows = candidateName('1.0.0-alpha.1', 'windows-x86_64');
    const licenseName = 'THIRD-PARTY-LICENSES.tar.gz';
    const { privateKey } = generateKeyPairSync('ed25519');
    const pin = rawPublicKey(privateKey);
    await writeFile(join(directory, linux), linuxHeader());
    await writeFile(join(directory, windows), windowsHeader());
    const bytes = await buildManifest(directory, tag);
    await writeFile(join(directory, 'certtally-release.json'), bytes);
    await writeFile(join(directory, 'certtally-release.sig'), signManifest(privateKey, pin, bytes, tag));
    await assert.rejects(prepareChecksums(directory, tag, 'a'.repeat(64)));
    await assert.rejects(prepareChecksums(directory, tag, pin), /ENOENT/);
    await mkdir(join(directory, licenseName));
    await assert.rejects(prepareChecksums(directory, tag, pin), /Invalid artifact/);
    await rm(join(directory, licenseName), { recursive: true });
    const licenses = Buffer.from('redistribution material fixture');
    await writeFile(join(directory, licenseName), licenses);
    const sums = await prepareChecksums(directory, tag, pin);
    assert.match(sums, new RegExp(`${createHash('sha256').update(licenses).digest('hex')}  THIRD-PARTY-LICENSES\\.tar\\.gz\n$`));
    assert.equal(await readFile(join(directory, 'SHA256SUMS'), 'utf8'), sums);
    assert.equal(await prepareChecksums(directory, tag, pin), sums);
    await writeFile(join(directory, licenseName), 'changed license archive');
    await assert.rejects(prepareChecksums(directory, tag, pin));
    assert.equal(await readFile(join(directory, 'SHA256SUMS'), 'utf8'), sums);
    await writeFile(join(directory, licenseName), licenses);
    await writeFile(join(directory, 'unexpected'), 'x');
    await assert.rejects(prepareChecksums(directory, tag, pin), /Unexpected files/);
    await rm(join(directory, 'unexpected'));
    await writeFile(join(directory, 'SHA256SUMS'), 'bad');
    await assert.rejects(prepareChecksums(directory, tag, pin));
    assert.equal(await readFile(join(directory, 'SHA256SUMS'), 'utf8'), 'bad');
    await writeFile(join(directory, windows), 'tampered');
    await assert.rejects(prepareChecksums(directory, tag, pin), /Artifact mismatch/);
  } finally { await rm(directory, { recursive: true, force: true }); }
});
