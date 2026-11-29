import test from 'node:test';
import assert from 'node:assert/strict';
import { createPrivateKey, generateKeyPairSync } from 'node:crypto';
import { mkdtemp, writeFile, readFile, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { artifactNames, buildManifest, parseReleaseTag, rawPublicKey, signManifest, verifyManifest, verifyDirectory, validateManifest } from '../scripts/release-signing.mjs';

const tag = 'v1.0.0';
const fixture = JSON.parse(await readFile(new URL('./release-signature-vector.json', import.meta.url), 'utf8'));
const bytes = Buffer.from(fixture.manifest, 'utf8');

test('shared Ed25519 release signature vector and exact bytes', () => {
  const key = createPrivateKey({ key: Buffer.concat([Buffer.from('302e020100300506032b657004220420', 'hex'), Buffer.alloc(32, 7)]), format: 'der', type: 'pkcs8' });
  assert.equal(rawPublicKey(key), fixture.pin);
  assert.equal(signManifest(key, fixture.pin, bytes, tag), fixture.signature);
  assert.equal(verifyManifest(fixture.pin, bytes, fixture.signature, tag).tag, tag);
  assert.throws(() => verifyManifest(fixture.pin, Buffer.concat([bytes, Buffer.from(' ')]), fixture.signature, tag));
  assert.throws(() => verifyManifest(fixture.pin, bytes, fixture.signature, 'v1.0.1'));
  assert.throws(() => verifyManifest('a'.repeat(64), bytes, fixture.signature, tag));
});

test('accept canonical tags only and reject malformed manifest artifacts', () => {
  assert.deepEqual(parseReleaseTag('v1.0.0'), { version: '1.0.0', prerelease: false });
  for (const channel of ['alpha', 'beta', 'rc']) {
    const prerelease = `1.0.0-${channel}.1`;
    assert.deepEqual(parseReleaseTag(`v${prerelease}`), { version: prerelease, prerelease: true });
    assert.deepEqual(artifactNames(`v${prerelease}`), [
      `certtally-${prerelease}-linux-x86_64.AppImage`,
      `certtally-${prerelease}-windows-x86_64.exe`,
    ]);
  }
  for (const invalid of ['1.0.0', 'v01.0.0', 'v1.0.0-rc.01', 'v1.0.0-beta', 'v1.0.0-preview.1', 'v1.0.0+build', 'v1.0/0', 'v4294967296.0.0', 'v1.0.0\n', 'v1.0.0-alpha.1\r', 'v1.0.0-beta.1\u2028']) assert.throws(() => artifactNames(invalid));
  for (const mutate of [v => v.artifacts[0].filename = '../payload', v => v.artifacts[1] = v.artifacts[0], v => v.artifacts[0].size = 0, v => v.artifacts[0].size = 2 ** 31, v => v.artifacts[0].sha256 = 'f'.repeat(63), v => v.artifacts[0].url = 'https://other.invalid']) {
    const value = JSON.parse(bytes.toString()); mutate(value);
    assert.throws(() => validateManifest(Buffer.from(JSON.stringify(value)), tag));
  }
});

test('sign and verify exactly two staged artifacts, reject file replacement and wrong signer', async () => {
  const directory = await mkdtemp(join(tmpdir(), 'certtally-release-test-'));
  try {
    const tag = 'v1.0.0-rc.1';
    const [linux, windows] = artifactNames(tag);
    await writeFile(join(directory, linux), 'linux');
    await writeFile(join(directory, windows), 'windows');
    const { privateKey } = generateKeyPairSync('ed25519');
    const pin = rawPublicKey(privateKey);
    const manifest = await buildManifest(directory, tag);
    const signature = signManifest(privateKey, pin, manifest, tag);
    assert.throws(() => signManifest(privateKey, fixture.pin, manifest, tag));
    await writeFile(join(directory, 'certtally-release.json'), manifest);
    await writeFile(join(directory, 'certtally-release.sig'), `${signature}\n`);
    assert.equal((await verifyDirectory(directory, tag, pin)).artifacts.length, 2);
    await assert.rejects(verifyDirectory(directory, 'v1.0.0', pin), /Invalid release manifest/);
    await writeFile(join(directory, linux), 'LINUX');
    await assert.rejects(verifyDirectory(directory, tag, pin), /Artifact mismatch/);
    await writeFile(join(directory, linux), 'shorter or longer');
    await assert.rejects(verifyDirectory(directory, tag, pin), /Artifact mismatch/);
  } finally { await rm(directory, { recursive: true, force: true }); }
});

test('release and catalogue trust remain independent during offline rotation',async()=>{
  const {checkPins,rotatedPin}=await import('../scripts/trust-pins.mjs');
  const other='1'.repeat(64), current='2'.repeat(64);
  const {publicKey}=generateKeyPairSync('ed25519');
  const pem=publicKey.export({format:'pem',type:'spki'}).toString();
  const next=rotatedPin(current,current,pem,other);
  assert.doesNotThrow(()=>checkPins(next,other,true));
  assert.throws(()=>checkPins('UNCONFIGURED',other,true));
  assert.throws(()=>checkPins(other,other,true));
  assert.throws(()=>rotatedPin(current,other,pem,other));
  assert.throws(()=>rotatedPin(current,current,pem,next));
});

test('one transition tag uses the previous trusted release pin and later tags use the new pin', async()=>{
  const {bridgePin}=await import('../scripts/trust-pins.mjs');
  const old='1'.repeat(64), next='2'.repeat(64), bridge={tag:'v2.10.0',previous:'v2.9.0'};
  assert.equal(bridgePin(bridge.tag,next,bridge,old),old);
  assert.equal(bridgePin('v2.11.0',next,bridge,old),next);
  assert.equal(bridgePin('v2.11.0-rc.1',next,bridge,old),next);
  assert.throws(()=>bridgePin('v2.10.0-beta.1',next,{...bridge,tag:'v2.10.0-beta.1'},old));
  assert.throws(()=>bridgePin(bridge.tag,next,{...bridge,previous:'v2.9.0-rc.1'},old));
  assert.throws(()=>bridgePin(bridge.tag,next,{...bridge,previous:'v3.0.0'},old));
  assert.throws(()=>bridgePin(bridge.tag,next,bridge,next));
});
