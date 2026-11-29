import { test } from 'node:test';
import assert from 'node:assert/strict';
import { browseRecords, possibleDuplicates, providerOptions } from '../src/lib/record-browser.js';

const record = (id, fields = {}) => ({id, title: 'Course 2', provider: 'Example', kind: 'course', archived: false, category_id: 1, status: 'completed', started_on: null, completed_on: '2026-03-01', ...fields});
const activities = [record('a'), record('b', {title:'Course 10', provider:' example ', completed_on:'2026-04-01'}), record('c', {title:'Workshop', kind:'workshop', provider:null, category_id:null, completed_on:null, started_on:'2026-03-01', status:'planned'}), record('d', {title:'Undated', completed_on:null, archived:true}), record('e', {title:'Missing provider literal', provider:'missing', completed_on:null})];
const ids = rows => rows.map(row => row.id);

test('provider suggestions deduplicate locally without rewriting original data', () => {
  assert.deepEqual(providerOptions(activities), ['Example','missing']);
  assert.equal(activities[1].provider, ' example ');
});
test('record filtering combines category, provider, date, archive, type and status', () => {
  assert.deepEqual(ids(browseRecords(activities,'activity',{provider:'provider:EXAMPLE',category:'1',from:'2026-03-01',to:'2026-03-01',type:'course',status:'completed'})), ['a']);
  assert.deepEqual(ids(browseRecords(activities,'activity',{provider:'missing',category:'__none__'})), ['c']);
  assert.deepEqual(ids(browseRecords(activities,'activity',{provider:'provider:missing'})), ['e']);
  assert.deepEqual(ids(browseRecords(activities,'activity',{archive:'archived'})), ['d']);
  assert.deepEqual(browseRecords(activities,'activity',{from:'2026-04-01',to:'2026-03-01'}), []);
  assert.deepEqual(ids(browseRecords(activities,'activity',{query:'course 2 example'})), ['a']);
});
test('sorting uses numeric names and puts unknown dates last in both date directions', () => {
  assert.deepEqual(ids(browseRecords(activities,'activity',{sort:'date_desc'})), ['b','a','c','e']);
  assert.deepEqual(ids(browseRecords(activities,'activity',{sort:'date_asc'})), ['a','c','b','e']);
  assert.deepEqual(ids(browseRecords(activities,'activity',{sort:'name_asc'})), ['a','b','e','c']);
  assert.deepEqual(ids(activities), ['a','b','c','d','e']);
});
test('duplicate warnings include archived records, ignore current record and allow repeat training on another date', () => {
  const archived = record('old',{archived:true});
  assert.deepEqual(ids(possibleDuplicates([...activities,archived],'activity',record('a'))), ['old']);
  assert.deepEqual(possibleDuplicates(activities,'activity',record('',{completed_on:'2026-03-02'})), []);
  assert.deepEqual(possibleDuplicates(activities,'activity',record('',{title:' '})), []);
});
test('certification filtering uses expiry and duplicate hints use issue dates or same-provider IDs', () => {
  const first = record('1',{kind:'renewable',title:'Certification',issued_on:'2023-02-01',expires_on:'2026-02-01',credential_id:'X-1'});
  const other = record('2',{kind:'lifetime',title:'Other',provider:'Elsewhere',issued_on:'2024-02-01',expires_on:null,credential_id:'X-1'});
  assert.deepEqual(ids(browseRecords([first,other],'certification',{from:'2026-02-01',to:'2026-02-01'})), ['1']);
  assert.deepEqual(ids(browseRecords([first,other],'certification',{type:'lifetime'})), ['2']);
  assert.deepEqual(ids(possibleDuplicates([first,other],'certification',{...first,id:'',title:'Different name'})), ['1']);
  assert.deepEqual(possibleDuplicates([first,other],'certification',{...first,id:'',issued_on:'2026-02-01',credential_id:'X-2'}), []);
});
