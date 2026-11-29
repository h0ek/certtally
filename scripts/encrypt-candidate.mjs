import { execFileSync, spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { lstat, mkdir, open, readFile, readdir, writeFile } from 'node:fs/promises';
import { join, resolve } from 'node:path';
import { Transform } from 'node:stream';
import { pipeline } from 'node:stream/promises';
import { fileURLToPath } from 'node:url';
import { candidateName } from './release-build.mjs';

const root = fileURLToPath(new URL('../', import.meta.url));
const ageHeader = Buffer.from('age-encryption.org/v1\n');
const maxArtifact = 1024 ** 3;

export function candidateRecipient(value) {
  if (typeof value !== 'string' || !/^age1[qpzry9x8gf2tvdw0s3jn54khce6mua7l]{58}$/.test(value) || value.trim() !== value) {
    throw Error('Set CERTTALLY_CANDIDATE_RECIPIENT to one public age X25519 recipient.');
  }
  return value;
}

export function candidateContext(env) {
  const { GITHUB_SHA: commit, GITHUB_RUN_ID: run_id, GITHUB_RUN_ATTEMPT: run_attempt } = env;
  if (typeof commit !== 'string' || commit.length !== 40 || !/^[a-f0-9]{40}$/.test(commit) ||
      ![run_id, run_attempt].every(value => typeof value === 'string' && value === value.trim() && /^[1-9][0-9]{0,19}$/.test(value))) {
    throw Error('Release candidate requires a GitHub commit, run ID and run attempt.');
  }
  return { schema_version: 1, commit, run_id, run_attempt };
}

function encryptionArgs(recipient) {
  return ['--encrypt', '--recipient', recipient];
}

function checkEncryption(executable, recipient) {
  try {
    const ciphertext = execFileSync(executable, encryptionArgs(recipient), {
      input: Buffer.from('CertTally release recipient check\n'),
      stdio: ['pipe', 'pipe', 'pipe'],
      timeout: 10_000,
    });
    if (!ciphertext.subarray(0, ageHeader.length).equals(ageHeader)) throw Error();
  } catch {
    throw Error('The pinned age executable could not encrypt to the configured public recipient.');
  }
}

async function encryptFile(executable, recipient, source, destination, expectedSize) {
  const hash = createHash('sha256');
  let size = 0;
  const recordBytes = new Transform({
    transform(chunk, _encoding, callback) {
      size += chunk.length;
      if (size > expectedSize) {
        callback(Error('The release candidate grew while being encrypted.'));
        return;
      }
      hash.update(chunk);
      callback(null, chunk);
    },
  });

  const input = await open(source, 'r');
  const age = spawn(executable, [...encryptionArgs(recipient), '--output', destination], {
    stdio: ['pipe', 'ignore', 'ignore'],
    timeout: 120_000,
  });
  const encrypted = new Promise((resolve, reject) => {
    age.once('error', reject);
    age.once('close', code => code === 0 ? resolve() : reject(Error('age encryption failed.')));
  });
  try {
    await Promise.all([pipeline(input.createReadStream(), recordBytes, age.stdin), encrypted]);
  } catch (error) {
    age.kill();
    throw error;
  } finally {
    await input.close();
  }
  if (size !== expectedSize) throw Error('The release candidate shrank while being encrypted.');

  const info = await lstat(destination);
  if (!info.isFile() || info.size <= size) throw Error('Invalid age ciphertext.');
  const ciphertext = await open(destination, 'r');
  try {
    const header = Buffer.alloc(ageHeader.length);
    const { bytesRead } = await ciphertext.read(header);
    if (bytesRead !== header.length || !header.equals(ageHeader)) throw Error('Invalid age ciphertext header.');
  } finally {
    await ciphertext.close();
  }
  return { size, sha256: hash.digest('hex') };
}

export async function stageEncryptedCandidate(buildDirectory, version, platform, executable, env = process.env) {
  const recipient = candidateRecipient(env.CERTTALLY_CANDIDATE_RECIPIENT);
  const context = candidateContext(env);
  const filename = candidateName(version, platform);
  const staging = join(buildDirectory, 'release-candidate');
  const candidates = await readdir(staging);
  if (candidates.length !== 1 || candidates[0] !== filename) throw Error('Expected exactly the staged platform candidate.');
  const source = join(staging, filename);
  const info = await lstat(source);
  if (!info.isFile() || info.size < 64 || info.size > maxArtifact) throw Error('Invalid staged release candidate.');

  const encrypted = join(buildDirectory, 'release-encrypted');
  const receipt = join(buildDirectory, 'release-receipt');
  await mkdir(encrypted, { mode: 0o700 });
  await mkdir(receipt, { mode: 0o700 });
  const artifact = await encryptFile(executable, recipient, source, join(encrypted, `${filename}.age`), info.size);
  const metadata = { ...context, platform, filename, ...artifact };
  await writeFile(join(receipt, 'receipt.json'), `${JSON.stringify(metadata)}\n`, { flag: 'wx', mode: 0o600 });
}

async function main(args) {
  const buildDirectory = join(root, '.build');
  const executable = join(buildDirectory, 'release-age', 'age', process.platform === 'win32' ? 'age.exe' : 'age');
  const recipient = candidateRecipient(process.env.CERTTALLY_CANDIDATE_RECIPIENT);
  if (args.length === 1 && args[0] === 'check-recipient') return;
  if (args.length === 1 && args[0] === 'check-encryption') return checkEncryption(executable, recipient);
  if (args.length !== 2 || args[0] !== 'encrypt') throw Error('Usage: node scripts/encrypt-candidate.mjs check-recipient | check-encryption | encrypt PLATFORM');
  const { version } = JSON.parse(await readFile(join(root, 'package.json'), 'utf8'));
  await stageEncryptedCandidate(buildDirectory, version, args[1], executable);
  console.log(`Encrypted ${args[1]} release candidate and recorded its receipt.`);
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main(process.argv.slice(2)).catch(error => { console.error(error.message); process.exitCode = 1; });
}
