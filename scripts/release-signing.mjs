import {rotatePin,manifestPin} from './trust-pins.mjs';
import { execFileSync } from 'node:child_process';
import { createHash, createPrivateKey, createPublicKey, sign, verify } from 'node:crypto';
import { lstat, open, readFile, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const context = Buffer.from('CertTally release manifest v1\0');
const pinFile = new URL('../release/trust/update-public-key.hex', import.meta.url);
const manifestName = 'certtally-release.json';
const signatureName = 'certtally-release.sig';
const maxManifest = 16 * 1024;
const maxArtifact = 1024 * 1024 * 1024;
const targets = ['linux-x86_64', 'windows-x86_64'];
const message = bytes => Buffer.concat([context, bytes]);
const releaseTag = /^v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(?:-(alpha|beta|rc)\.(0|[1-9][0-9]*))?$/;

export function parseReleaseTag(tag) {
  const fields = typeof tag === 'string' && tag === tag.trim() ? releaseTag.exec(tag) : null;
  if (!fields || fields.slice(1, 4).some(part => Number(part) > 0xffffffff)) {
    throw Error('Expected canonical release tag vMAJOR.MINOR.PATCH with optional -alpha.N, -beta.N or -rc.N');
  }
  return { version: tag.slice(1), prerelease: fields[4] !== undefined };
}

export function artifactNames(tag) {
  const { version } = parseReleaseTag(tag);
  return [`certtally-${version}-linux-x86_64.AppImage`, `certtally-${version}-windows-x86_64.exe`];
}

function exactKeys(value, keys) {
  return value !== null && typeof value === 'object' && !Array.isArray(value) && Object.keys(value).length === keys.length && keys.every(key => Object.hasOwn(value, key));
}

export function validateManifest(bytes, tag) {
  const names = artifactNames(tag);
  if (!Buffer.isBuffer(bytes) || bytes.length > maxManifest) throw Error('Release manifest exceeds size limit');
  const value = JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(bytes));
  if (!exactKeys(value, ['schema_version', 'tag', 'artifacts']) || value.schema_version !== 1 || value.tag !== tag || !Array.isArray(value.artifacts) || value.artifacts.length !== 2) throw Error('Invalid release manifest');
  for (const [index, target] of targets.entries()) {
    const matching = value.artifacts.filter(item => item?.target === target);
    const item = matching[0];
    if (matching.length !== 1 || !exactKeys(item, ['target', 'filename', 'size', 'sha256']) || item.filename !== names[index] || !Number.isSafeInteger(item.size) || item.size < 1 || item.size > maxArtifact || typeof item.sha256 !== 'string' || item.sha256.length !== 64 || !/^[0-9a-f]{64}$/.test(item.sha256)) throw Error('Invalid release artifact metadata');
  }
  return value;
}

export function rawPublicKey(key) {
  const jwk = (key.type === 'public' ? key : createPublicKey(key)).export({ format: 'jwk' });
  if (jwk.kty !== 'OKP' || jwk.crv !== 'Ed25519') throw Error('Expected Ed25519 key');
  return Buffer.from(jwk.x, 'base64url').toString('hex');
}

function validPin(pin) { return typeof pin === 'string' && pin.length === 64 && /^[0-9a-f]{64}$/.test(pin); }

export function verifyManifest(pin, bytes, signature, tag) {
  if (!validPin(pin) || typeof signature !== 'string' || signature.length !== 128 || !/^[0-9a-f]{128}$/.test(signature) || !Buffer.isBuffer(bytes) || bytes.length > maxManifest) throw Error('Invalid signing material');
  const key = createPublicKey({ format: 'jwk', key: { kty: 'OKP', crv: 'Ed25519', x: Buffer.from(pin, 'hex').toString('base64url') } });
  if (!verify(null, message(bytes), key, Buffer.from(signature, 'hex'))) throw Error('Release signature verification failed');
  return validateManifest(bytes, tag);
}

export function signManifest(key, pin, bytes, tag) {
  validateManifest(bytes, tag);
  if (key.type !== 'private' || rawPublicKey(key) !== pin) throw Error('Private key does not match pinned update public key');
  return sign(null, message(bytes), key).toString('hex');
}

export async function hashArtifact(path) {
  const before = await lstat(path);
  if (!before.isFile() || before.size < 1 || before.size > maxArtifact) throw Error(`Invalid artifact file: ${path}`);
  const file = await open(path, 'r');
  try {
    const opened = await file.stat();
    if (!opened.isFile() || opened.size !== before.size) throw Error('Artifact changed before hashing');
    const hash = createHash('sha256');
    let size = 0;
    for await (const chunk of file.createReadStream({ autoClose: false })) {
      size += chunk.length;
      if (size > opened.size) throw Error('Artifact grew during hashing');
      hash.update(chunk);
    }
    if (size !== opened.size) throw Error('Artifact changed during hashing');
    return { size, sha256: hash.digest('hex') };
  } finally { await file.close(); }
}

export async function buildManifest(directory, tag) {
  const names = artifactNames(tag);
  const artifacts = [];
  for (const [index, filename] of names.entries()) artifacts.push({ target: targets[index], filename, ...await hashArtifact(join(directory, filename)) });
  return Buffer.from(`${JSON.stringify({ schema_version: 1, tag, artifacts }, null, 2)}\n`);
}

async function readBounded(path, limit) {
  const info = await lstat(path);
  if (!info.isFile() || info.size > limit) throw Error(`Invalid metadata file: ${path}`);
  const handle = await open(path, 'r');
  try {
    const buffer = Buffer.alloc(limit + 1);
    let used = 0;
    while (used < buffer.length) {
      const { bytesRead } = await handle.read(buffer, used, buffer.length - used, null);
      if (!bytesRead) break;
      used += bytesRead;
    }
    if (used > limit) throw Error('Metadata exceeds size limit');
    return buffer.subarray(0, used);
  } finally { await handle.close(); }
}

export async function verifyDirectory(directory, tag, pin) {
  const bytes = await readBounded(join(directory, manifestName), maxManifest);
  const signature = (await readBounded(join(directory, signatureName), 130)).toString('utf8').trim();
  const manifest = verifyManifest(pin, bytes, signature, tag);
  for (const artifact of manifest.artifacts) {
    const result = await hashArtifact(join(directory, artifact.filename));
    if (result.size !== artifact.size || result.sha256 !== artifact.sha256) throw Error(`Artifact mismatch: ${artifact.filename}`);
  }
  return manifest;
}

async function main(args) {
  const pin = (await readFile(pinFile, 'utf8')).trim();
  const [action, ...rest] = args;
  if (action === 'rotate' && rest.length === 2) return rotatePin(pinFile,new URL('../templates/trust/catalog-public-key.hex',import.meta.url),rest[0],rest[1]);
  if (action === 'pin' && rest.length === 1) {
    if (pin !== 'UNCONFIGURED') throw Error('Update key already pinned; rotation requires reviewed source change');
    const pem = await readFile(rest[0], 'utf8');
    if (!pem.trimStart().startsWith('-----BEGIN PUBLIC KEY-----')) throw Error('Supply public PEM only');
    const raw = rawPublicKey(createPublicKey(pem));
    await writeFile(pinFile, `${raw}\n`);
    console.log(`Pinned update public key: ${raw}`);
    return;
  }
  if (action === '--check' && rest.length === 0) {
    if (pin !== 'UNCONFIGURED' && !validPin(pin)) throw Error('Invalid update public key');
    console.log(pin === 'UNCONFIGURED' ? 'Update signing unconfigured; newer releases cannot be verified.' : 'Update public key configured.');
    return;
  }
  if (!['sign', 'verify'].includes(action) || rest.length !== (action === 'sign' ? 3 : 2)) throw Error('Usage: node scripts/release-signing.mjs --check | pin PUBLIC_PEM | sign DIRECTORY TAG PRIVATE_PEM | verify DIRECTORY TAG');
  if (!validPin(pin)) throw Error('Configure the update public key before signing or verifying a release');
  const [directory, tag, keyPath] = rest;
  parseReleaseTag(tag);
  if (action === 'sign') {
    execFileSync(process.execPath, [fileURLToPath(new URL('./release-build.mjs', import.meta.url)), 'check'], {
      env: { ...process.env, GITHUB_REF: `refs/tags/${tag}` },
      stdio: 'inherit',
    });
  }
  const signingPin = await manifestPin(tag,pin);
  if (action === 'sign') {
    const bytes = await buildManifest(directory, tag);
    const signature = signManifest(createPrivateKey(await readFile(keyPath)), signingPin, bytes, tag);
    verifyManifest(signingPin, bytes, signature, tag);
    await writeFile(join(directory, manifestName), bytes, { flag: 'wx' });
    await writeFile(join(directory, signatureName), `${signature}\n`, { flag: 'wx' });
  }
  await verifyDirectory(directory, tag, signingPin);
  console.log(`Verified ${tag}: both signed release artifacts match.`);
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) main(process.argv.slice(2)).catch(error => { console.error(error.message); process.exitCode = 1; });
