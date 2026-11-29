import assert from 'node:assert/strict';
import { generateKeyPairSync } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { rawPublicKey, signIndex, verifyIndex, checkFreshness } from '../scripts/catalogue-signing.mjs';

const index = readFileSync(new URL('../templates/catalog/index.json', import.meta.url));

test('Ed25519 signature covers the exact catalogue bytes', () => {
  const { privateKey } = generateKeyPairSync('ed25519');
  const pin = rawPublicKey(privateKey);
  const signature = signIndex(privateKey, pin, index);
  assert.equal(verifyIndex(pin, index, signature), true);
  assert.equal(verifyIndex(pin, Buffer.concat([index, Buffer.from(' ')]), signature), false);
  assert.equal(verifyIndex(pin, index, signature.slice(0, -2)), false);
  assert.equal(verifyIndex(pin, index, '0'.repeat(128)), false);
});

test('catalogue signing refuses unconfigured or mismatched keys', () => {
  const a = generateKeyPairSync('ed25519').privateKey;
  const b = generateKeyPairSync('ed25519').privateKey;
  const pin = rawPublicKey(a);
  const signature = signIndex(a, pin, index);
  assert.throws(() => signIndex(b, pin, index));
  assert.throws(() => signIndex(a, 'UNCONFIGURED', index));
  assert.equal(verifyIndex(rawPublicKey(b), index, signature), false);
  assert.equal(verifyIndex('UNCONFIGURED', index, signature), false);
  assert.throws(() => signIndex(a, pin, Buffer.alloc(1024 * 1024 + 1)));
});

test('public interoperability fixture verifies without a private key', () => {
  const vector = JSON.parse(readFileSync(new URL('./catalogue-signature-vector.json', import.meta.url), 'utf8'));
  assert.equal(verifyIndex(vector.public_key, Buffer.from(vector.index), vector.signature), true);
});

test('catalogue freshness rejects expired, future and excessively long releases', () => {
  const parsed = JSON.parse(index);
  assert.doesNotThrow(() => checkFreshness(index, parsed.issued_at));
  assert.throws(() => checkFreshness(index, parsed.issued_at - 301));
  assert.throws(() => checkFreshness(index, parsed.expires_at));
  const long = Buffer.from(JSON.stringify({ ...parsed, expires_at: parsed.issued_at + 91 * 86400 }));
  assert.throws(() => checkFreshness(long, parsed.issued_at));
});
