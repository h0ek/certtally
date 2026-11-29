import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import assert from 'node:assert/strict';

const read = path => JSON.parse(readFileSync(new URL(path, import.meta.url), 'utf8'));
const references = read('../templates/rules/provider-reference-v1.json');
const pack = read('../templates/certifications/provider-starter-pack.json');

test('provider references match bundled template revisions and credit targets', () => {
  const identities = new Set();
  for (const reference of references) {
    const identity = `${reference.template_id}@${reference.revision}`;
    assert(!identities.has(identity));
    identities.add(identity);
    const template = pack.templates.find(t => t.id === reference.template_id && t.revision === reference.revision);
    assert(template);
    assert.equal(template.data.requirements.credit_unit, 'CPE');
    assert.equal(template.data.requirements.cycle_minimum_milli, reference.total_minimum_milli);
    assert.equal(new URL(reference.source_url).protocol, 'https:');
    assert.match(reference.verified_on, /^\d{4}-\d{2}-\d{2}$/);
    const labels = new Set();
    for (const category of reference.categories) {
      assert(!labels.has(category.label));
      labels.add(category.label);
      assert(category.maximum_milli === null || (Number.isSafeInteger(category.maximum_milli) && category.maximum_milli >= 0));
      assert(category.max_certifications === null || (Number.isInteger(category.max_certifications) && category.max_certifications > 0));
    }
  }
  assert.equal(identities.size, 7);
});

test('ISC2 group targets and GIAC reference caps preserve distinct rules', () => {
  const groupMinimums = { cc: 45000, cissp: 90000, sscp: 45000, cgrc: 45000, ccsp: 60000, csslp: 60000 };
  for (const [name, minimum] of Object.entries(groupMinimums)) {
    const reference = references.find(r => r.template_id === `isc2.${name}`);
    assert.equal(reference.group_a_minimum_milli, minimum);
    assert.deepEqual(reference.categories.map(c => [c.label, c.maximum_milli]), [['Group A', null], ['Group B', null]]);
  }
  const giac = references.find(r => r.template_id === 'giac.standard-renewal');
  assert.equal(giac.group_a_minimum_milli, null);
  assert.deepEqual(giac.categories.map(c => c.maximum_milli), [36000, 36000, 18000, 12000, 12000, 12000, 12000]);
  assert.deepEqual(giac.categories.map(c => c.max_certifications), [5, 3, 3, 3, 3, 3, 3]);
});
