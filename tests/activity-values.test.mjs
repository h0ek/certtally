import test from 'node:test';
import assert from 'node:assert/strict';
import { creditPair, activityDefaults, creditsFromHours } from '../src/lib/activity-values.js';

test('activity credits distinguish unknown from zero and require a unit', () => {
  assert.deepEqual(creditPair('', ''), { amount: null, unit: null });
  assert.deepEqual(creditPair('0', ' CPE '), { amount: 0, unit: 'CPE' });
  assert.deepEqual(creditPair('1.125', 'CEU'), { amount: 1125, unit: 'CEU' });
  assert.throws(() => creditPair('1', ''));
  assert.throws(() => creditPair('', 'CPE'));
  assert.throws(() => creditPair('-1', 'CPE'));
});

test('activity template suggests values without completing an activity or accepting claims', () => {
  const result = activityDefaults({ title: 'Example course', provider: 'Example', data: { type: 'activity', kind: 'course', category: 'Learning', hours_milli: 2500, official_credit_milli: 0, credit_unit: 'CPE' } });
  assert.deepEqual(result, { title: 'Example course', provider: 'Example', kind: 'course', hours: '2.5', official: '0', officialUnit: 'CPE', categoryName: 'Learning' });
  assert.throws(() => activityDefaults({ data: { type: 'certification' } }));
});

test('hours become declared credits only on explicit request with a unit', () => {
  assert.deepEqual(creditsFromHours('2.125', '', '', ' CPE '), { claimed: '2.125', claimedUnit: 'CPE' });
  assert.deepEqual(creditsFromHours('0', '', '', 'CEU'), { claimed: '0', claimedUnit: 'CEU' });
  assert.throws(() => creditsFromHours('2', '0', '', 'CPE'));
  assert.throws(() => creditsFromHours('2', '', '0', 'CPE'));
  assert.throws(() => creditsFromHours('', '', '', 'CPE'));
  assert.throws(() => creditsFromHours('2', '', '', ''));
  assert.throws(() => creditsFromHours('-1', '', '', 'CPE'));
  assert.throws(() => creditsFromHours('1.2345', '', '', 'CPE'));
});
