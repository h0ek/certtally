import test from 'node:test';
import assert from 'node:assert/strict';
import { suggestedExpiry } from '../src/lib/certification-dates.js';

test('expiry suggestion adds calendar months and clamps the day', () => {
  assert.equal(suggestedExpiry('2024-02-29', 36), '2027-02-28');
  assert.equal(suggestedExpiry('2024-01-31', 1), '2024-02-29');
  assert.equal(suggestedExpiry('2025-12-15', 36), '2028-12-15');
  assert.equal(suggestedExpiry('0001-01-01', 1), '0001-02-01');
});

test('expiry suggestion does not invent dates from invalid or missing inputs', () => {
  for (const date of ['', '2025-02-29', '0000-01-01', '2025-2-01', '9999-12-31']) assert.equal(suggestedExpiry(date, 36), null);
  for (const months of [null, 0, -1, 1.5, 1201]) assert.equal(suggestedExpiry('2025-01-01', months), null);
});
