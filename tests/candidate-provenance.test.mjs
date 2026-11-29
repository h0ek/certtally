import assert from 'node:assert/strict';
import { test } from 'node:test';
import { verifyCandidateReceipt, verifyCandidateRun } from '../scripts/candidate-provenance.mjs';

const tag = 'v1.0.0-alpha.1';
const commit = 'a'.repeat(40);
const repository = { full_name: 'h0ek/certtally' };
const run = {
  id: 123,
  run_attempt: 2,
  repository,
  head_repository: repository,
  path: '.github/workflows/release.yml',
  event: 'push',
  head_branch: tag,
  head_sha: commit,
  status: 'completed',
  conclusion: 'success',
};

test('only the successful tag run from the official workflow can stage a draft', () => {
  assert.deepEqual(verifyCandidateRun(run, tag, commit), { id: '123', attempt: '2', commit });
  const substitutions = [
    { id: '123' },
    { run_attempt: 0 },
    { head_repository: { full_name: 'another/certtally' } },
    { repository: { full_name: 'another/certtally' } },
    { event: 'workflow_dispatch', head_branch: 'main' },
    { path: '.github/workflows/ci.yml' },
    { head_branch: 'v1.0.0-beta.1' },
    { head_sha: 'b'.repeat(40) },
    { status: 'in_progress' },
    { conclusion: 'failure' },
  ];
  for (const replacement of substitutions) {
    assert.throws(() => verifyCandidateRun({ ...run, ...replacement }, tag, commit), /successful Release builds/);
  }
});

test('a main dispatch can be verified for private QA only', () => {
  const manual = { ...run, event: 'workflow_dispatch', head_branch: 'main' };
  assert.equal(verifyCandidateRun(manual, tag, commit, true).attempt, '2');
  assert.throws(() => verifyCandidateRun(manual, tag, commit), /tag push/);
  assert.throws(() => verifyCandidateRun(run, tag, commit, true), /dispatch from main/);
});

test('hosted receipt must identify the exact executable and the current run attempt', () => {
  const hosted = verifyCandidateRun(run, tag, commit);
  const artifact = {
    filename: 'certtally-1.0.0-alpha.1-windows-x86_64.exe',
    target: 'windows-x86_64',
    size: 1234,
    sha256: 'c'.repeat(64),
  };
  const receipt = {
    schema_version: 1,
    commit,
    run_id: hosted.id,
    run_attempt: hosted.attempt,
    platform: artifact.target,
    filename: artifact.filename,
    size: artifact.size,
    sha256: artifact.sha256,
  };
  assert.doesNotThrow(() => verifyCandidateReceipt(receipt, hosted, artifact));
  for (const replacement of [
    { schema_version: 2 },
    { extra: true },
    { commit: 'b'.repeat(40) },
    { run_id: '124' },
    { run_attempt: '1' },
    { platform: 'linux-x86_64' },
    { filename: 'other.exe' },
    { size: 1235 },
    { sha256: 'd'.repeat(64) },
  ]) {
    assert.throws(() => verifyCandidateReceipt({ ...receipt, ...replacement }, hosted, artifact), /does not match/);
  }
});
