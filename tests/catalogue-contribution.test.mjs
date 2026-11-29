import assert from 'node:assert/strict';
import { generateKeyPairSync } from 'node:crypto';
import { test } from 'node:test';
import { rawPublicKey, signIndex } from '../scripts/catalogue-signing.mjs';
import { checkCatalogueContribution, checkRevisionHistory } from '../scripts/check-catalogue-contribution.mjs';

const first = {id: 'example.certification', revision: 1, sha256: 'a'.repeat(64)};
const third = {...first, revision: 3, sha256: 'b'.repeat(64)};
const fourth = {...first, revision: 4, sha256: 'c'.repeat(64)};
const baseline = {generation: 5, entries: [first, third]};
const proposal = {...baseline, entries: [first, third, fourth]};
const encode = value => Buffer.from(JSON.stringify(value));

test('contributions must retain the bytes of historical revisions and add only newer revisions', () => {
  assert.doesNotThrow(() => checkRevisionHistory(baseline, proposal));
  assert.throws(() => checkRevisionHistory(baseline, {entries: [third, fourth]}), /changed or was removed/);
  assert.throws(() => checkRevisionHistory(baseline, {entries: [{...first, sha256: fourth.sha256}, third]}), /changed or was removed/);
  assert.throws(() => checkRevisionHistory(baseline, {entries: [first, {...fourth, revision: 2}, third]}), /must follow/);
});

test('only a verified base signature can remain temporarily unchanged in a review', () => {
  const {privateKey} = generateKeyPairSync('ed25519');
  const pin = rawPublicKey(privateKey);
  const index = encode(baseline);
  const signedBase = {index, pin, signature: Buffer.from(signIndex(privateKey, pin, index))};
  const contribution = {...signedBase, index: encode(proposal)};
  assert.equal(checkCatalogueContribution(signedBase, contribution, true), true);
  assert.equal(checkCatalogueContribution(signedBase, signedBase, true), false);
  assert.equal(checkCatalogueContribution(signedBase, {...contribution, signature: null}, true), false);
  const changedSignature = Buffer.concat([signedBase.signature, Buffer.from('\n')]);
  assert.equal(checkCatalogueContribution(signedBase, {...contribution, signature: changedSignature}, true), false);
  assert.throws(() => checkCatalogueContribution(signedBase, {...contribution, pin: 'UNCONFIGURED'}, true), /pin cannot be removed/);
  const invalid = Buffer.from('a'.repeat(128));
  assert.throws(() => checkCatalogueContribution(
    {...signedBase, signature: invalid}, {...contribution, signature: invalid}, true,
  ), /failed verification/);
});

test('publication checks require newer generations for changes to a signed catalogue', () => {
  const configured = {index: encode(baseline), pin: 'a'.repeat(64)};
  const contribution = {...configured, index: encode(proposal)};
  assert.throws(() => checkCatalogueContribution(configured, {
    ...configured, pin: 'UNCONFIGURED',
  }, false), /pin cannot be removed/);
  assert.throws(() => checkCatalogueContribution(configured, contribution, false), /higher generation/);
  assert.equal(checkCatalogueContribution(configured, {
    ...contribution, index: encode({...proposal, generation: 6}),
  }, false), false);
  assert.equal(checkCatalogueContribution({...configured, pin: 'UNCONFIGURED'}, contribution, false), false);
});
