import test from 'node:test';
import assert from 'node:assert/strict';
import { matchesReportRow, progressPercent } from '../src/lib/report-values.js';

test('report search preserves null and matches case-insensitively', () => {
  assert.equal(matchesReportRow([null,'Example Course','0'], ' course '), true);
  assert.equal(matchesReportRow([null,'0'], '0'), true);
  assert.equal(matchesReportRow([null], 'null'), false);
  assert.equal(matchesReportRow([null], ''), true);
});

test('progress distinguishes unknown and zero targets and caps only the visual indicator', () => {
  assert.equal(progressPercent('12','60'),20);
  assert.equal(progressPercent('0','60'),0);
  assert.equal(progressPercent('120','60'),100);
  assert.equal(progressPercent(null,'60'),null);
  assert.equal(progressPercent('0','0'),null);
});
