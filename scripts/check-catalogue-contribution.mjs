import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { verifyIndex } from './catalogue-signing.mjs';

const root = fileURLToPath(new URL('../', import.meta.url));
const indexPath = 'templates/catalog/index.json';
const pinPath = 'templates/trust/catalog-public-key.hex';
const signaturePath = 'templates/catalog/index.sig';

const identity = entry => `${entry.id}@${entry.revision}`;

export function checkRevisionHistory(previous, current) {
  const previousRevisions = new Map();
  const currentByIdentity = new Map(current.entries.map(entry => [identity(entry), entry.sha256]));
  const existing = new Set();
  for (const entry of previous.entries) {
    const key = identity(entry);
    if (currentByIdentity.get(key) !== entry.sha256) {
      throw Error(`Published template revision changed or was removed: ${key}. Keep its original content and create a new revision.`);
    }
    existing.add(key);
    previousRevisions.set(entry.id, Math.max(previousRevisions.get(entry.id) ?? 0, entry.revision));
  }
  for (const entry of current.entries) {
    const key = identity(entry);
    if (!existing.has(key) && entry.revision <= (previousRevisions.get(entry.id) ?? 0)) {
      throw Error(`New template revision must follow the published revisions: ${key}.`);
    }
  }
}

export function checkCatalogueContribution(previous, current, review) {
  const oldIndex = JSON.parse(previous.index);
  const newIndex = JSON.parse(current.index);
  checkRevisionHistory(oldIndex, newIndex);
  if (previous.pin !== 'UNCONFIGURED' && current.pin === 'UNCONFIGURED') {
    throw Error('A configured catalogue pin cannot be removed. Follow the catalogue key rotation procedure.');
  }
  if (previous.index.equals(current.index)) return false;

  if (!review) {
    if (previous.pin !== 'UNCONFIGURED' && newIndex.generation <= oldIndex.generation) {
      throw Error('A changed, previously signed catalogue needs a higher generation.');
    }
    return false;
  }

  if (previous.pin === 'UNCONFIGURED' || current.pin !== previous.pin || !previous.signature
      || !current.signature?.equals(previous.signature)) return false;
  if (previous.signature.length > 130
      || !verifyIndex(previous.pin, previous.index, previous.signature.toString('utf8').trim())) {
    throw Error('Cannot review an unchanged catalogue signature that failed verification on the base commit.');
  }
  return true;
}

function git(args) {
  return execFileSync('git', args, { cwd: root, maxBuffer: 2 * 1024 * 1024 });
}

function currentSignature() {
  try {
    return readFileSync(new URL(`../${signaturePath}`, import.meta.url));
  } catch (error) {
    if (error.code === 'ENOENT') return null;
    throw error;
  }
}

function main([mode, base, ...rest]) {
  if (!['--review', '--publish'].includes(mode) || !/^[a-f0-9]{40}$/.test(base ?? '') || rest.length) {
    throw Error('Usage: node scripts/check-catalogue-contribution.mjs --review|--publish BASE_COMMIT');
  }
  const hasSignature = git(['ls-tree', '--name-only', base, '--', signaturePath]).length > 0;
  const baseline = path => git(['show', `${base}:${path}`]);
  const previous = {
    index: baseline(indexPath),
    pin: baseline(pinPath).toString('utf8').trim(),
    signature: hasSignature ? baseline(signaturePath) : null,
  };
  const current = {
    index: readFileSync(new URL(`../${indexPath}`, import.meta.url)),
    pin: readFileSync(new URL(`../${pinPath}`, import.meta.url), 'utf8').trim(),
    signature: currentSignature(),
  };
  if (checkCatalogueContribution(previous, current, mode === '--review')) {
    console.log('Catalogue changes preserved published revisions. Sign the approved index before merging.');
  } else {
    execFileSync(process.execPath, ['scripts/catalogue-signing.mjs', '--check'], { cwd: root, stdio: 'inherit' });
  }
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  try {
    main(process.argv.slice(2));
  } catch (error) {
    console.error(error.message);
    process.exitCode = 1;
  }
}
