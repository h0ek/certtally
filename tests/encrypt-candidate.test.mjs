import assert from 'node:assert/strict';
import { mkdir, mkdtemp, readdir, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { candidateContext, candidateRecipient, stageEncryptedCandidate } from '../scripts/encrypt-candidate.mjs';

const platform = 'linux-x86_64';
const version = '1.0.0-alpha.1';
const filename = `certtally-${version}-${platform}.AppImage`;
const recipient = `age1${'q'.repeat(58)}`;
const env = {
  CERTTALLY_CANDIDATE_RECIPIENT: recipient,
  GITHUB_SHA: 'a'.repeat(40),
  GITHUB_RUN_ID: '46270896223',
  GITHUB_RUN_ATTEMPT: '2',
};

test('only one public age X25519 recipient can be used for a candidate', () => {
  assert.equal(candidateRecipient(recipient), recipient);
  for (const value of [undefined, '', recipient.toUpperCase(), `${recipient}\n`, `${recipient} ${recipient}`, 'ssh-ed25519 AAAA', 'age1plugin']) {
    assert.throws(() => candidateRecipient(value), /public age X25519 recipient/);
  }
});

test('candidate receipts use exact GitHub commit, run and attempt identifiers', () => {
  assert.deepEqual(candidateContext(env), {
    schema_version: 1,
    commit: env.GITHUB_SHA,
    run_id: env.GITHUB_RUN_ID,
    run_attempt: env.GITHUB_RUN_ATTEMPT,
  });
  for (const changes of [
    { GITHUB_SHA: 'b'.repeat(39) },
    { GITHUB_SHA: `${'b'.repeat(39)}\n` },
    { GITHUB_SHA: 'z'.repeat(40) },
    { GITHUB_RUN_ID: 1 },
    { GITHUB_RUN_ID: '01' },
    { GITHUB_RUN_ATTEMPT: '0' },
    { GITHUB_RUN_ATTEMPT: '2\n' },
  ]) assert.throws(() => candidateContext({ ...env, ...changes }), /GitHub commit, run ID and run attempt/);
});

async function candidateFixture(t) {
  const directory = await mkdtemp(join(tmpdir(), 'ct-age-'));
  t.after(() => rm(directory, { recursive: true, force: true }));
  const staging = join(directory, 'release-candidate');
  await mkdir(staging);
  await writeFile(join(staging, filename), Buffer.alloc(1024));
  return { directory, staging };
}

test('candidate encryption only accepts the staged platform binary', async t => {
  const { directory, staging } = await candidateFixture(t);
  await writeFile(join(staging, 'unexpected'), 'unexpected');
  await assert.rejects(stageEncryptedCandidate(directory, version, platform, process.execPath, env), /Expected exactly the staged platform candidate/);
  assert.deepEqual(await readdir(directory), ['release-candidate']);
});

test('failed encryption leaves the candidate without an uploadable receipt', async t => {
  const { directory } = await candidateFixture(t);
  await assert.rejects(stageEncryptedCandidate(directory, version, platform, process.execPath, env));
  assert.deepEqual(await readdir(join(directory, 'release-receipt')), []);
  assert.deepEqual(await readdir(join(directory, 'release-encrypted')), []);
});
