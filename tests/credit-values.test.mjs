import { test } from 'node:test';
import assert from 'node:assert/strict';
import { displayMilli, localCivilToday } from '../src/lib/credit-values.js';

test('credit display preserves zero and unknown', () => {
  assert.equal(displayMilli(0), '0');
  assert.equal(displayMilli(null), 'Unknown');
  assert.equal(displayMilli(12345), '12.345');
  assert.equal(displayMilli(12500), '12.5');
  assert.equal(displayMilli(-1), 'Unknown');
  assert.equal(displayMilli(Number.MAX_SAFE_INTEGER + 1), 'Unknown');
});

test('civil date uses local calendar fields', () => {
  assert.equal(localCivilToday(new Date(2026, 10, 26, 23, 59)), '2026-11-26');
});
