import {test} from 'node:test';
import assert from 'node:assert/strict';
import {feeChoices, renewalDateSuggestion, credentialExpirySuggestion, comptiaRenewalEffect} from '../src/lib/issuer-guidance.js';
const template=(anchor,scope='credential',cadence='per_cycle',options=[])=>({data:{type:'certification',requirements:{cycle_months:36,fee_cadence:cadence,fee:{minor_units:15000,currency:'USD',exponent:2}}},policy:{renewal_anchor:anchor,fee_scope:scope,fee_options:options}});
test('expiry suggestions respect the recorded anchor and do not invent unknown dates',()=>{
  assert.equal(renewalDateSuggestion(template('previous_expiry'),'2024-02-29','2024-01-01'),'2027-02-28');
  assert.equal(renewalDateSuggestion(template('completion_date'),'2024-02-29','2024-03-15'),'2027-03-15');
  assert.equal(renewalDateSuggestion(template('completion_date'),'2024-02-29','2024-02-01'),null);
  assert.equal(renewalDateSuggestion(template('unknown'),'2024-02-29','2024-03-15'),null);
  assert.equal(renewalDateSuggestion(null,'2024-02-29','2024-03-15'),null);
});
test('fee choices retain distinct conditional prices and never imply membership or annual cycle links',()=>{
  const amount={minor_units:24900,currency:'USD',exponent:2};
  assert.deepEqual(feeChoices(template('unknown','conditional','per_cycle',[{condition:'discount',amount}]))[0],{scope:'conditional',cadence:'per_cycle',cycleLinked:true,condition:'discount',amount});
  assert.equal(feeChoices(template('unknown','membership','annual'))[0].cycleLinked,false);
  assert.equal(feeChoices(template('unknown','credential','annual'))[0].cycleLinked,false);
  assert.equal(feeChoices(template('unknown','none')).length,0);
  assert.equal(feeChoices(null).length,0);
});

test('confirmed early successors use the completion anchor and CEH expiry is entered separately',()=>{
  assert.equal(renewalDateSuggestion(template('completion_date'),'2025-12-31','2025-11-10','2025-11-10'),'2028-11-10');
  assert.equal(credentialExpirySuggestion({...template('unknown'),id:'eccouncil.ceh'},'2025-01-01'),null);
  assert.equal(credentialExpirySuggestion({...template('unknown'),derived_from:{id:'eccouncil.ceh'}},'2025-01-01'),null);
});

test('CompTIA differentiates the initial sibling exam, renewal, lower credentials and unknown pairs',()=>{
  for (const event of ['earned','renewed']) assert.equal(comptiaRenewalEffect('comptia.security-plus','comptia.network-plus',event),'full');
  assert.equal(comptiaRenewalEffect('comptia.cysa-plus','comptia.pentest-plus','earned'),'initial_exam');
  assert.equal(comptiaRenewalEffect('comptia.pentest-plus','comptia.cysa-plus','renewed'),'manual_credit');
  assert.equal(comptiaRenewalEffect('comptia.a-plus','comptia.security-plus','renewed'),'no_full_renewal');
  assert.equal(comptiaRenewalEffect('custom.security-plus','comptia.network-plus','earned'),null);
});

test('CRISC and CGEIT apply distinct effective revisions and Mile2 uses its CEU cycle', async () => {
  const {readFile} = await import('node:fs/promises');
  const {templates} = JSON.parse(await readFile(new URL('../templates/certifications/provider-starter-pack.json', import.meta.url)));
  const rules = JSON.parse(await readFile(new URL('../templates/rules/isaca-2027.json', import.meta.url)));
  for (const id of ['isaca.crisc','isaca.cgeit']) {
    const [current,next] = templates.filter(t=>t.id===id).sort((a,b)=>a.revision-b.revision);
    assert.deepEqual([current.effective_on,next.effective_on],[null,'2027-01-01']);
    assert.deepEqual(current.policy.fee_options.map(o=>o.amount.minor_units),[4500,8500,2500,5000]);
    assert.equal(rules.find(r=>r.template_id===id&&r.revision===next.revision).group_a_minimum_milli,90000);
  }
  const mile2=templates.find(t=>t.id==='mile2.cisso');
  const req=mile2.data.requirements;
  assert.deepEqual([mile2.effective_on,req.cycle_months,req.credit_unit,req.cycle_minimum_milli,req.fee],['2017-01-01',36,'CEU',60000,null]);
});
