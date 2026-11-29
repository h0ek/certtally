import test from 'node:test';
import assert from 'node:assert/strict';
import { nextTabIndex } from '../src/lib/keyboard-navigation.js';

test('settings tabs support wrapping arrows and boundary keys', () => {
  assert.equal(nextTabIndex(0, 7, 'ArrowLeft'), 6);
  assert.equal(nextTabIndex(6, 7, 'ArrowRight'), 0);
  assert.equal(nextTabIndex(2, 7, 'ArrowLeft'), 1);
  assert.equal(nextTabIndex(2, 7, 'ArrowRight'), 3);
  assert.equal(nextTabIndex(5, 7, 'Home'), 0);
  assert.equal(nextTabIndex(1, 7, 'End'), 6);
  assert.equal(nextTabIndex(0, 1, 'ArrowLeft'), 0);
});

test('unhandled keys and invalid tab indexes never move focus', () => {
  for (const key of ['Tab', 'Enter', ' ', 'ArrowDown', 'Escape']) assert.equal(nextTabIndex(1, 7, key), null);
  for (const [index, count] of [[-1, 7], [7, 7], [0, 0], [1.5, 7], [0, Infinity], [NaN, 7]]) assert.equal(nextTabIndex(index, count, 'Home'), null);
});
