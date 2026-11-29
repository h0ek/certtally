import test from 'node:test';
import assert from 'node:assert/strict';
import { candidateMatches, creditsFromHours } from '../src/lib/eligibility-review.js';

const candidate = { title: 'Synthetic Training', provider: 'Test issuer', kind: 'course', source: 'review_required', evidence_count: 0, evidence_required: true };
const filters = { search: '', kind: '', source: '', evidence: '' };

test('candidate filters combine without assigning eligibility', () => {
  const matches = (values, record = candidate) => candidateMatches(record, { ...filters, ...values });
  assert.equal(matches({ search: ' ISSUER ', kind: 'course', evidence: 'missing_required' }), true);
  assert.equal(matches({ search: 'training', source: 'official' }), false);
  assert.equal(matches({ kind: 'exam' }), false);
  assert.equal(matches({ evidence: 'missing_required' }, { ...candidate, evidence_required: null }), false);
  assert.equal(matches({ evidence: 'present' }, { ...candidate, evidence_count: 1 }), true);
  assert.equal(matches({ evidence: 'none' }, { ...candidate, evidence_count: 1 }), false);
  assert.equal(matches({ search: 'missing' }, { ...candidate, provider: null }), false);
});

test('hour conversion uses explicit positive rates and exact milliunits', () => {
  assert.equal(creditsFromHours(2125, '1'), 2125);
  assert.equal(creditsFromHours(7500, '0.1'), 750);
  assert.equal(creditsFromHours(0, '2'), 0);
  assert.equal(creditsFromHours(3000, '1.25'), 3750);
  for (const rate of ['', '0', '-1', '1e2', '1.0001', '1000001']) assert.throws(() => creditsFromHours(1000, rate));
  for (const hours of [null, -1, 0.1, Infinity]) assert.throws(() => creditsFromHours(hours, '1'));
  assert.throws(() => creditsFromHours(1, '0.1'), /three decimal/);
  assert.throws(() => creditsFromHours(Number.MAX_SAFE_INTEGER, '2'), /precision/);
});
