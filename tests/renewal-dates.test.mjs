import test from 'node:test';
import assert from 'node:assert/strict';
import { nextCivilDay } from '../src/lib/renewal-dates.js';

test('next cycle suggestion handles leap days and year rollover', () => {
  assert.equal(nextCivilDay('2024-02-28'), '2024-02-29');
  assert.equal(nextCivilDay('2024-02-29'), '2024-03-01');
  assert.equal(nextCivilDay('2025-12-31'), '2026-01-01');
});

test('next cycle suggestion rejects invalid and out of range dates', () => {
  for (const date of ['', '2025-02-29', '0000-01-01', '9999-12-31', null]) assert.equal(nextCivilDay(date), null);
});
