import { createHash } from 'node:crypto';
import { mkdir, readFile, readdir, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('../templates/', import.meta.url));
const out = join(root, 'catalog');
const args = process.argv.slice(2);
if (args.length > 1 || (args.length === 1 && args[0] !== '--check')) throw Error('Usage: node scripts/build-template-index.mjs [--check]');
const check = args.includes('--check');
const maxPack = 2 * 1024 * 1024;
const validId = id => typeof id === 'string' && id.length >= 3 && id.length <= 120 && /^[a-z][a-z0-9-]*(\.[a-z][a-z0-9-]*)+$/.test(id) && id.split('.').every(p => !p.endsWith('-')) && !id.startsWith('custom.');
const validText = s => typeof s === 'string' && s.trim().length > 0 && [...s].length <= 120 && !/[\p{Cc}]/u.test(s);

async function files(dir) {
  const result = [];
  for (const entry of (await readdir(dir, { withFileTypes: true })).sort((a, b) => a.name < b.name ? -1 : a.name > b.name ? 1 : 0)) {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) result.push(...await files(path));
    else if (entry.isFile() && entry.name.endsWith('.json')) result.push(path);
    else if (entry.isSymbolicLink()) throw Error(`Symlink not allowed: ${path}`);
  }
  return result;
}

const output = new Map();
const entries = [];
const identities = new Set();
for (const path of [...await files(join(root, 'certifications')), ...await files(join(root, 'activities'))]) {
  const raw = await readFile(path);
  if (raw.length > maxPack) throw Error(`Oversized pack: ${path}`);
  const pack = JSON.parse(raw);
  if (!pack || typeof pack !== 'object' || Object.keys(pack).sort().join(',') !== 'schema_version,templates' || ![1, 2].includes(pack.schema_version) || !Array.isArray(pack.templates) || pack.templates.length < 1 || pack.templates.length > 500) throw Error(`Invalid pack: ${path}`);
  for (const t of pack.templates) {
    if (!validId(t.id) || !Number.isInteger(t.revision) || t.revision < 1 || t.revision > 0xffffffff || !validText(t.title) || (t.provider !== null && !validText(t.provider)) || !['certification', 'activity'].includes(t.data?.type)) throw Error(`Invalid metadata: ${path}`);
    const key = `${t.id}@${t.revision}`;
    if (identities.has(key)) throw Error(`Duplicate template revision: ${key}`);
    identities.add(key);
    const bytes = Buffer.from(JSON.stringify({ schema_version: pack.schema_version, templates: [t] }, null, 2) + '\n');
    if (bytes.length > maxPack) throw Error(`Oversized template: ${key}`);
    const sha256 = createHash('sha256').update(bytes).digest('hex');
    output.set(`${sha256}.json`, bytes);
    entries.push({ id: t.id, revision: t.revision, title: t.title, provider: t.provider, kind: t.data.type, sha256 });
  }
}
entries.sort((a, b) => a.id < b.id ? -1 : a.id > b.id ? 1 : a.revision - b.revision);
const release = JSON.parse(await readFile(join(root, 'trust', 'catalog-release.json'), 'utf8'));
if (!release || Object.keys(release).sort().join(',') !== 'expires_at,generation,issued_at' || !Number.isInteger(release.generation) || release.generation < 1 || release.generation > 0xffffffff || !Number.isSafeInteger(release.issued_at) || !Number.isSafeInteger(release.expires_at) || release.issued_at < 1 || release.expires_at <= release.issued_at || release.expires_at - release.issued_at > 90 * 86400) throw Error('Invalid catalogue release metadata');
const index = Buffer.from(JSON.stringify({ schema_version: 2, generation: release.generation, issued_at: release.issued_at, expires_at: release.expires_at, entries }, null, 2) + '\n');
if (entries.length > 2000 || index.length > 1024 * 1024) throw Error('Catalogue index exceeds size limit');
output.set('index.json', index);
if (!check) await mkdir(out, { recursive: true });
for (const entry of await readdir(out, {withFileTypes: true})) {
  if (!entry.isFile() || (!output.has(entry.name) && entry.name !== 'index.sig')) {
    throw Error('Unexpected catalogue file: ' + entry.name);
  }
}
for (const [name, bytes] of output) {
  const path = join(out, name);
  if (check) {
    if (!(await readFile(path)).equals(bytes)) throw Error(`Stale catalogue file: ${name}`);
  } else {
    await writeFile(path, bytes);
  }
}
console.log(`Catalogue ${check ? 'verified' : 'generated'}: ${entries.length} template revision(s).`);
