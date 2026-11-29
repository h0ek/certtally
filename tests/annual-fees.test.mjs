import { test } from 'node:test';
import assert from 'node:assert/strict';
import { annualFeeDates } from '../src/lib/issuer-guidance.js';

test('annual fee dates use the original anniversary including leap years', () => {
  assert.deepEqual(annualFeeDates('2024-02-29', 5), ['2024-02-29','2025-02-28','2026-02-28','2027-02-28','2028-02-29']);
  assert.deepEqual(annualFeeDates('2026-12-31', 2), ['2026-12-31','2027-12-31']);
  assert.deepEqual(annualFeeDates('9999-12-31', 1), ['9999-12-31']);
});
test('annual schedules reject invalid dates, bounds and counts without partial output', () => {
  for (const [date, count] of [['2025-02-29',2],['0000-01-01',2],['9999-12-31',2],['2026-01-01',0],['2026-01-01',11],['2026-01-01',1.5],[null,2],['2026-01-01','2']]) assert.deepEqual(annualFeeDates(date,count), []);
});
