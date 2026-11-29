import test from 'node:test';
import assert from 'node:assert/strict';
import { expiryReminder, dashboardReminders, certificationReminders } from '../src/lib/reminders.js';
import { normalizeReminders, normalizeRenewalWindow } from '../src/lib/preferences.js';

test('expiry reminders distinguish unknown, expired and exact local civil boundaries', () => {
  assert.equal(expiryReminder(null, '2026-01-01'), null);
  assert.equal(expiryReminder('2025-02-29', '2026-01-01'), null);
  assert.equal(expiryReminder('2026-01-01', 'bad'), null);
  assert.equal(expiryReminder('2024-02-29', '2024-03-01').days, -1);
  assert.equal(expiryReminder('2026-01-01', '2026-01-01').label, 'Expires today');
  assert.equal(expiryReminder('2026-01-31', '2026-01-01').severity, 'urgent');
  assert.equal(expiryReminder('2026-02-01', '2026-01-01').severity, 'warning');
  assert.equal(expiryReminder('2026-04-01', '2026-01-01').severity, 'warning');
  assert.equal(expiryReminder('2026-04-02', '2026-01-01').severity, 'normal');
});

test('reminders only use known positive counts without inventing missing metrics', () => {
  const rows = [['Pending claims', '2'], ['Expired certifications', '0'], ['Required evidence missing', null], ['Fees overdue or due within 30 days', '1'], ['Expiring within 90 days', 'bad']];
  assert.deepEqual(dashboardReminders(rows).map(item => item.count), [1, 2]);
  assert.deepEqual(dashboardReminders([]), []);
  assert.equal(normalizeReminders(null), true);
  assert.equal(normalizeReminders('false'), false);
});


test('configurable certification windows respect archived, future and lifetime records', () => {
  const entry = {archived:false, issued_on:'2025-01-01', expires_on:'2026-03-02', kind:'fixed_expiry'};
  const records = [entry, {...entry, expires_on:'2025-12-31'}, {...entry, archived:true}, {...entry, issued_on:'2026-02-01'}, {...entry, kind:'lifetime'}, {...entry, expires_on:null}];
  assert.deepEqual(certificationReminders(records, '2026-01-01', 30).map(x=>x.count), [1]);
  assert.deepEqual(certificationReminders(records, '2026-01-01', 60).map(x=>x.count), [1,1]);
  assert.equal(expiryReminder('2026-03-02','2026-01-01',30).severity,'normal');
  assert.equal(expiryReminder('2026-03-02','2026-01-01',60).severity,'warning');
  assert.equal(normalizeRenewalWindow('180'),180);
  assert.equal(normalizeRenewalWindow('0'),90);
  assert.equal(normalizeRenewalWindow(null),90);
});
