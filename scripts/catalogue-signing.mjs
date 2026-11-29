import {rotatePin} from './trust-pins.mjs';
import { createPrivateKey, createPublicKey, sign, verify } from 'node:crypto';
import { readFile, writeFile } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';
import { execFileSync } from 'node:child_process';

const context = Buffer.from('CertTally catalogue index v2\0', 'utf8');
const root = new URL('../', import.meta.url);
const pinFile = new URL('templates/trust/catalog-public-key.hex', root);
const indexFile = new URL('templates/catalog/index.json', root);
const signatureFile = new URL('templates/catalog/index.sig', root);
const message = bytes => Buffer.concat([context, bytes]);

export function rawPublicKey(key) {
  const jwk = createPublicKey(key).export({ format: 'jwk' });
  if (jwk.kty !== 'OKP' || jwk.crv !== 'Ed25519') throw Error('Expected an Ed25519 key');
  return Buffer.from(jwk.x, 'base64url').toString('hex');
}

export function verifyIndex(pin, index, signature) {
  if (!/^[0-9a-f]{64}$/.test(pin) || !/^[0-9a-f]{128}$/.test(signature)) return false;
  if (index.length > 1024 * 1024) return false;
  const key = createPublicKey({ format: 'jwk', key: { kty: 'OKP', crv: 'Ed25519', x: Buffer.from(pin, 'hex').toString('base64url') } });
  return verify(null, message(index), key, Buffer.from(signature, 'hex'));
}

export function signIndex(key, pin, index) {
  if (rawPublicKey(key) !== pin) throw Error('Private key does not match pinned catalogue public key');
  if (index.length > 1024 * 1024) throw Error('Index exceeds size limit');
  return sign(null, message(index), key).toString('hex');
}

export function checkFreshness(index, now = Math.floor(Date.now() / 1000)) {
  const value = JSON.parse(index.toString('utf8'));
  if (value.schema_version !== 2 || !Number.isInteger(value.generation) || value.generation < 1 || value.generation > 0xffffffff || !Number.isSafeInteger(value.issued_at) || !Number.isSafeInteger(value.expires_at) || value.issued_at < 1 || value.expires_at <= value.issued_at || value.expires_at - value.issued_at > 90 * 86400 || value.issued_at > now + 300 || value.expires_at <= now) throw Error('Catalogue release metadata is invalid, expired or not yet valid');
}

async function checkSignature(requireConfigured = false) {
  const pin = (await readFile(pinFile, 'utf8')).trim();
  if (pin === 'UNCONFIGURED') {
    if (requireConfigured) throw Error('A public release requires a pinned catalogue key and signature');
    try { await readFile(signatureFile); } catch (error) {
      if (error.code === 'ENOENT') { console.log('Catalogue signing unconfigured; remote access disabled.'); return; }
      throw error;
    }
    throw Error('Unexpected signature without a pinned public key');
  }
  const index = await readFile(indexFile);
  const raw = await readFile(signatureFile);
  if (raw.length > 130) throw Error('Oversized catalogue signature');
  const signature = raw.toString('utf8').trim();
  if (!verifyIndex(pin, index, signature)) throw Error('Invalid catalogue signature');
  if (requireConfigured) checkFreshness(index);
  console.log('Catalogue signature verified.');
}

async function main(args) {
  if (args.length === 3 && args[0] === 'rotate') return rotatePin(pinFile,new URL('../release/trust/update-public-key.hex',import.meta.url),args[1],args[2]);
  if (args.length === 1 && ['--check', '--release-check'].includes(args[0])) return checkSignature(args[0] === '--release-check');
  if (args.length !== 2 || !['pin', 'sign'].includes(args[0])) throw Error('Usage: node scripts/catalogue-signing.mjs --check | --release-check | pin PUBLIC_PEM | sign PRIVATE_PEM');
  const [action, path] = args;
  const pin = (await readFile(pinFile, 'utf8')).trim();
  if (action === 'pin') {
    if (pin !== 'UNCONFIGURED') throw Error('Public key already pinned; rotation requires an explicit reviewed code change');
    const key = await readFile(path);
    if (!key.toString('utf8').trimStart().startsWith('-----BEGIN PUBLIC KEY-----')) throw Error('Provide a public PEM, never a private key');
    const raw = rawPublicKey(key);
    await writeFile(pinFile, `${raw}\n`);
    console.log(`Pinned catalogue public key: ${raw}`);
    return;
  }
  execFileSync(process.execPath, [fileURLToPath(new URL('scripts/build-template-index.mjs', root)), '--check'], { stdio: 'inherit' });
  const key = createPrivateKey(await readFile(path));
  const index = await readFile(indexFile);
  checkFreshness(index);
  const signature = signIndex(key, pin, index);
  if (!verifyIndex(pin, index, signature)) throw Error('Generated signature failed verification');
  await writeFile(signatureFile, `${signature}\n`);
  await checkSignature();
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  main(process.argv.slice(2)).catch(error => { console.error(error.message); process.exitCode = 1; });
}
