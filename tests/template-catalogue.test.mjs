import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { cp, mkdir, mkdtemp, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { execFileSync } from 'node:child_process';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';

const catalogue = new URL('../templates/catalog/', import.meta.url);
const index = JSON.parse(readFileSync(new URL('index.json', catalogue), 'utf8'));

test('online catalogue generation is reproducible and current', () => {
  const script = new URL('../scripts/build-template-index.mjs', import.meta.url);
  execFileSync(process.execPath, [fileURLToPath(script), '--check']);
});

test('catalogue digests, identities and preview metadata match published packs', () => {
  assert.equal(index.schema_version, 2);
  assert.ok(index.generation > 0);
  assert.ok(index.expires_at > index.issued_at);
  assert.ok(index.entries.length > 0);
  const identities = new Set();
  for (const entry of index.entries) {
    assert.match(entry.sha256, /^[0-9a-f]{64}$/);
    const bytes = readFileSync(new URL(`${entry.sha256}.json`, catalogue));
    assert.equal(createHash('sha256').update(bytes).digest('hex'), entry.sha256);
    const pack = JSON.parse(bytes);
    assert.equal(pack.templates.length, 1);
    const [template] = pack.templates;
    assert.deepEqual([template.id, template.revision, template.title, template.provider, template.data.type], [entry.id, entry.revision, entry.title, entry.provider, entry.kind]);
    const identity = `${entry.id}@${entry.revision}`;
    assert.ok(!identities.has(identity));
    identities.add(identity);
  }
});

test('catalogue check rejects an unindexed payload in the distribution directory', async () => {
  const temporary = await mkdtemp(join(tmpdir(), 'certtally-catalogue-'));
  try {
    await cp(new URL('../templates/', import.meta.url), join(temporary, 'templates'), {recursive: true});
    await mkdir(join(temporary, 'scripts'));
    const script = join(temporary, 'scripts', 'build-template-index.mjs');
    await cp(new URL('../scripts/build-template-index.mjs', import.meta.url), script);
    await writeFile(join(temporary, 'templates', 'catalog', 'orphan.json'), '{}');
    assert.throws(() => execFileSync(process.execPath, [script, '--check'], {stdio: 'pipe'}), /Unexpected catalogue file/);
  } finally {
    await rm(temporary, {recursive: true, force: true});
  }
});
