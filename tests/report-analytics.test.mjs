import { test } from 'node:test';
import assert from 'node:assert/strict';
import { learningBars } from '../src/lib/report-values.js';

test('learning bars preserve exact display values and distinguish unknown from zero', () => {
  assert.deepEqual(learningBars([['2026','2','1.25','0'],['2025','1','2.5','0'],['2024','1',null,'1'],['2023','1','0','0']]), [
    {year:'2026',hours:'1.25',percent:50}, {year:'2025',hours:'2.5',percent:100}, {year:'2023',hours:'0',percent:0}
  ]);
  assert.deepEqual(learningBars([['2026','1','0','0']]), [{year:'2026',hours:'0',percent:0}]);
});

test('report pages retain every matching row, including the final partial page', async () => {
  const { reportPage } = await import('../src/lib/report-values.js');
  const rows = Array.from({length: 251}, (_, i) => [String(i)]);
  assert.deepEqual([1,2,3].flatMap(page => reportPage(rows,page).rows),rows);
  assert.deepEqual(reportPage(rows,4),{page:3,pages:3,from:201,to:251,rows:rows.slice(200)});
  assert.deepEqual(reportPage([],99),{page:1,pages:1,from:0,to:0,rows:[]});
  assert.equal(reportPage(rows,NaN).page,1);
});

test('minor units display without floating-point rounding or invented amounts', async () => {
  const { minorUnitsDisplay } = await import('../src/lib/report-values.js');
  assert.equal(minorUnitsDisplay('9007199254740991','2'),'90071992547409.91');
  assert.equal(minorUnitsDisplay('1','3'),'0.001');
  assert.equal(minorUnitsDisplay('0','2'),'0.00');
  assert.equal(minorUnitsDisplay('500','0'),'500');
  assert.equal(minorUnitsDisplay(null,'2'),null);
  assert.equal(minorUnitsDisplay('1','5'),null);
});
