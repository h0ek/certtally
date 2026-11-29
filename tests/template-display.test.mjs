import test from 'node:test';
import assert from 'node:assert/strict';
import { quantity, feeLabel } from '../src/lib/template-display.js';

test('template quantities distinguish unknown and zero', () => {
  assert.equal(quantity(null, 'CPE'), 'Unknown');
  assert.equal(quantity(0, 'CPE'), '0 CPE');
  assert.equal(quantity(1250, 'h'), '1.25 h');
});

test('template fees preserve explicit currency and precision', () => {
  assert.equal(feeLabel(null), 'Unknown');
  assert.equal(feeLabel({ minor_units: 0, currency: 'USD', exponent: 2 }), '0.00 USD');
  assert.equal(feeLabel({ minor_units: 49900, currency: 'USD', exponent: 2 }), '499.00 USD');
});
