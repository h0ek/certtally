import test from 'node:test';
import assert from 'node:assert/strict';
import { normalizeTheme, normalizeStartupCheck } from '../src/lib/preferences.js';

test('theme defaults to system for invalid values', () => {
  assert.equal(normalizeTheme(null), 'system');
  assert.equal(normalizeTheme('invalid'), 'system');
  assert.equal(normalizeTheme('dark'), 'dark');
  assert.equal(normalizeTheme('light'), 'light');
});

test('network check is opt-in', () => {
  assert.equal(normalizeStartupCheck(null), false);
  assert.equal(normalizeStartupCheck('false'), false);
  assert.equal(normalizeStartupCheck('true'), true);
});
