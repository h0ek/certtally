import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { buildPolicy, policyDraft } from '../src/lib/provider-policy-editor.js';

const pack = JSON.parse(readFileSync(new URL('../templates/certifications/provider-starter-pack.json', import.meta.url), 'utf8'));
const requirements = { fee_cadence: 'unknown', fee: null };

test('all renewable bundled policies round-trip without changing source snapshots', () => {
  for (const template of pack.templates.filter(t => t.data.kind === 'renewable' && t.policy)) {
    const original = JSON.stringify(template.policy);
    const draft = policyDraft(template.policy);
    assert.deepEqual(buildPolicy(draft, template.data.requirements), template.policy, template.id);
    draft.notes.push('New local eligibility note');
    if (draft.routes.length) draft.routes[0].description = 'Changed locally';
    if (draft.options.length) draft.options[0].condition = 'Changed locally';
    assert.equal(JSON.stringify(template.policy), original);
  }
});

test('optional policy, exact zero fees and explicit route conditions', () => {
  const draft = policyDraft(null);
  assert.equal(buildPolicy(draft, requirements), null);
  draft.enabled = true;
  draft.feeScope = 'conditional';
  draft.renewalAnchor = 'previous_expiry';
  draft.options.push({ condition: 'Member rate', amount: '0', currency: 'usd', exponent: '2' });
  draft.routes.push({ kind: 'exam', description: 'Pass the renewal exam' });
  draft.notes.push('Only eligible learning counts.');
  const value = buildPolicy(draft, requirements);
  assert.deepEqual(value.fee_options[0].amount, { minor_units: 0, currency: 'USD', exponent: 2 });
  assert.deepEqual(value.routes, draft.routes);
  assert.deepEqual(value.notes, draft.notes);
  draft.enabled = false;
  assert.equal(buildPolicy(draft, requirements), null);
});

test('rejects invalid conditional fees, scopes, routes and notes', () => {
  const draft = policyDraft(null);
  draft.enabled = true;
  draft.feeScope = 'conditional';
  const option = { condition: 'Member', amount: '1.23', currency: 'EUR', exponent: '2' };
  draft.options.push(option);
  for (const [field, invalid] of [['amount', ''], ['amount', '-1'], ['amount', '1.234'], ['exponent', '5'], ['exponent', ''], ['currency', 'XX'], ['condition', ' ']]) {
    const previous = option[field];
    option[field] = invalid;
    assert.throws(() => buildPolicy(draft, requirements));
    option[field] = previous;
  }
  draft.feeScope = 'none';
  assert.throws(() => buildPolicy(draft, requirements));
  draft.feeScope = 'conditional';
  assert.throws(() => buildPolicy(draft, { ...requirements, fee_cadence: 'none' }));
  draft.routes.push({ kind: 'invalid', description: 'Test' });
  assert.throws(() => buildPolicy(draft, requirements));
  draft.routes = [];
  draft.notes = ['invalid\nline'];
  assert.throws(() => buildPolicy(draft, requirements));
  draft.notes = Array(17).fill('Note');
  assert.throws(() => buildPolicy(draft, requirements));
});
