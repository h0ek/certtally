import { test } from 'node:test';
import assert from 'node:assert/strict';
import { decimalUnits, unitsText, customId } from '../src/lib/template-editor.js';

test('exact quantities distinguish zero and blank', () => {
  assert.equal(decimalUnits('', 3), null);
  assert.equal(decimalUnits('0', 3), 0);
  assert.equal(decimalUnits('1.001', 3), 1001);
  assert.equal(decimalUnits('135.00', 2), 13500);
  assert.equal(unitsText(1001, 3), '1.001');
  assert.equal(unitsText(0, 3), '0');
});
test('rejects unsupported precision and invalid numbers', () => {
  for (const value of ['-1', '1e2', '1.0001', '1000000000001', 'NaN']) assert.throws(() => decimalUnits(value, 3));
});
test('custom IDs use random lowercase identifiers', () => {
  assert.match(customId(), /^custom\.t-[a-f0-9]{32}$/);
  assert.notEqual(customId(), customId());
});
