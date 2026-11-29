import {test} from 'node:test';
import assert from 'node:assert/strict';
import {feeStatus} from '../src/lib/fee-status.js';
const today='2026-11-26';
const fee={waived:false,amount_minor:100,due_on:'2026-12-26'};
test('fee status distinguishes unknown, zero, paid and overpaid',()=>{
  assert.equal(feeStatus({...fee,amount_minor:null},0,today),'Amount unknown');
  assert.equal(feeStatus({...fee,amount_minor:null},20,today),'Paid amount recorded; requirement unknown');
  assert.equal(feeStatus({...fee,amount_minor:0},0,today),'Paid');
  assert.equal(feeStatus(fee,100,today),'Paid');
  assert.equal(feeStatus(fee,101,today),'Overpaid');
  assert.equal(feeStatus({...fee,waived:true},0,today),'Waived');
});
test('fee due dates and partial payments use local civil boundaries',()=>{
  assert.equal(feeStatus(fee,0,today),'Due soon');
  assert.equal(feeStatus({...fee,due_on:'2026-12-27'},0,today),'Unpaid');
  assert.equal(feeStatus({...fee,due_on:today},20,today),'Partially paid · Due soon');
  assert.equal(feeStatus({...fee,due_on:'2026-11-25'},0,today),'Overdue');
  assert.equal(feeStatus({...fee,due_on:'2026-11-25'},20,today),'Partially paid · Overdue');
  assert.equal(feeStatus({...fee,due_on:null},20,today),'Partially paid');
});
