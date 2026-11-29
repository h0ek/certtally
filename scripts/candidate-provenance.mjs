import { lstat, readFile } from 'node:fs/promises';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { buildManifest, validateManifest } from './release-signing.mjs';

const repository = 'h0ek/certtally';
const positiveInteger = value => Number.isSafeInteger(value) && value > 0;

export function verifyCandidateRun(run, tag, commit, manual = false) {
  const branch = manual ? 'main' : tag;
  const event = manual ? 'workflow_dispatch' : 'push';
  if (!run || !positiveInteger(run.id) || !positiveInteger(run.run_attempt) ||
      run.repository?.full_name !== repository || run.head_repository?.full_name !== repository ||
      run.path !== '.github/workflows/release.yml' || run.event !== event ||
      run.head_branch !== branch || run.head_sha !== commit || !/^[0-9a-f]{40}$/u.test(commit) ||
      run.status !== 'completed' || run.conclusion !== 'success') {
    throw Error(`Use a successful Release builds ${manual ? 'dispatch from main' : 'tag push'} for the exact commit.`);
  }
  return { id: String(run.id), attempt: String(run.run_attempt), commit };
}

export function verifyCandidateReceipt(receipt, run, artifact) {
  if (!receipt || Object.keys(receipt).sort().join(',') !== 'commit,filename,platform,run_attempt,run_id,schema_version,sha256,size' ||
      receipt.schema_version !== 1 || receipt.commit !== run.commit ||
      receipt.run_id !== run.id || receipt.run_attempt !== run.attempt ||
      receipt.platform !== artifact.target || receipt.filename !== artifact.filename ||
      receipt.size !== artifact.size || receipt.sha256 !== artifact.sha256) {
    throw Error(`Hosted build receipt does not match the executable: ${artifact.filename}`);
  }
}

async function readBounded(path, limit) {
  const info = await lstat(path);
  if (!info.isFile() || info.size > limit) throw Error('Invalid candidate verification file');
  return readFile(path);
}

async function main(args) {
  const [command, runFile, tag, commit, receipts, directory] = args;
  if (!(command === 'attempt' && args.length === 4) && !(['verify', 'review'].includes(command) && args.length === 6)) {
    throw Error('Usage: node scripts/candidate-provenance.mjs attempt RUN_JSON TAG COMMIT | verify|review RUN_JSON TAG COMMIT RECEIPTS EXECUTABLE_DIRECTORY');
  }
  const run = verifyCandidateRun(JSON.parse(await readBounded(runFile, 128 * 1024)), tag, commit, command === 'review');
  if (command === 'attempt') {
    console.log(run.attempt);
    return;
  }
  const manifest = validateManifest(await buildManifest(directory, tag), tag);
  for (const artifact of manifest.artifacts) {
    const path = join(receipts, `certtally-${artifact.target}-receipt-attempt-${run.attempt}`, 'receipt.json');
    verifyCandidateReceipt(JSON.parse(await readBounded(path, 4096)), run, artifact);
  }
  console.log('Both executables match their hosted build receipts.');
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main(process.argv.slice(2)).catch(error => { console.error(error.message); process.exitCode = 1; });
}
