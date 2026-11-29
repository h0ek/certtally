<script lang="ts">
  import {onMount} from 'svelte';
  import {annualFeeDates, feeChoices, type FeeChoice} from './lib/issuer-guidance.js';
  import type {Template} from './lib/template-types';
  import {invoke} from '@tauri-apps/api/core';
  import {decimalUnits,unitsText} from './lib/template-editor.js';
  import {localCivilToday} from './lib/credit-values.js';
  import Evidence from './Evidence.svelte';
  import {feeStatus} from './lib/fee-status.js';
  type Cert={id:string;title:string};
  type Cycle={id:string;starts_on:string;ends_on:string;status:string;template:Template|null};
  type Fee={id:string;title:string;due_on:string|null;amount_minor:number|null;currency:string;exponent:number;cycle_id:string|null;notes:string|null;waived:boolean;certification_ids:string[]};
  type Payment={id:string;fee_id:string;paid_on:string;amount_minor:number;reference:string|null;notes:string|null};
  type Entry={amf_grace_ends_on?:string|null;fee:Fee;payments:Payment[];paid_minor:number};
  let {workspaceId,certificationId=null,standalone=false}: {workspaceId:string;certificationId?:string|null;standalone?:boolean}=$props();
  let records=$state<Entry[]>([]), certs=$state<Cert[]>([]), cycles=$state<Cycle[]>([]), busy=$state(false), error=$state(''), message=$state('');
  let suggestions=$state<Fee[]>([]);
  let guidanceCert=$state(''), guidanceCycle=$state<Cycle|null>(null);
  let choices=$derived(feeChoices(guidanceCycle?.template));
  async function loadGuidance() {
    const id=guidanceCert;
    guidanceCycle=null;
    if (!id) return;
    await run(async()=>{
      const entries=await invoke<Cycle[]>('renewal_list',{workspaceId,certificationId:id});
      if(guidanceCert===id)guidanceCycle=entries.find(cycle=>cycle.status==='recorded')??null;
      if(!guidanceCycle)message='No recorded current cycle with issuer requirements.';
    });
  }
  function useChoice(choice:FeeChoice) {
    const cycle=guidanceCycle;
    if(!cycle?.template||!guidanceCert)return;
    const template=cycle.template;
    const cert=certs.find(item=>item.id===guidanceCert);
    const fee:Fee={id:'',title:`${(cert?.title??template.title).slice(0,90)} fee`,due_on:null,amount_minor:choice.amount?.minor_units??null,currency:choice.amount?.currency??'',exponent:choice.amount?.exponent??2,cycle_id:choice.cycleLinked?cycle.id:null,notes:`From ${template.id} r${template.revision}: ${choice.condition}. Verify issuer amount, scope and due date before saving.`,waived:false,certification_ids:[guidanceCert]};
    begin(fee, choice.cadence==='annual');
    isc2Amf=template.id.startsWith('isc2.') && choice.scope==='membership';
  }
  onMount(()=>{if(standalone)void run(refresh);});
  let draft=$state<Fee|null>(null), amount=$state(''), paidDraft=$state<Payment|null>(null), paidAmount=$state(''), remove=$state<{kind:string;id:string}|null>(null);
  let isc2Amf=$state(false);
  let annualMode=$state(false), annualYears=$state('3'), annualConfirmed=$state(false);
  let annualDates=$derived(annualFeeDates(draft?.due_on??null,Number(annualYears)));
  let annualReview=$state('');
  let annualKey=$derived(JSON.stringify([draft?.title,draft?.due_on,annualYears,amount,draft?.currency,draft?.exponent,draft?.certification_ids,draft?.notes]));
  function money(n:number|null,fee:Fee){return n===null?'Unknown':`${unitsText(n,fee.exponent)} ${fee.currency}`;}
  function status(item:Entry){return feeStatus(item.fee,item.paid_minor,localCivilToday());}
  function statusClass(item:Entry){const s=status(item);return s.includes('Overdue')?'m4-danger':s.includes('Due soon')||s.includes('Partially')?'m4-warning':s==='Paid'||s==='Waived'?'m4-success':'muted';}
  async function refresh(){records=await invoke<Entry[]>('fee_list',{workspaceId,certificationId});certs=await invoke<Cert[]>('certification_list',{workspaceId});suggestions=[];guidanceCycle=null;guidanceCert=certificationId??'';}
  async function run(action:()=>Promise<void>){if(busy)return;busy=true;error='';message='';try{await action();}catch(e){error=String(e);}finally{busy=false;}}
  async function loadCycles(){cycles=[];if(draft?.certification_ids.length===1){cycles=await invoke<Cycle[]>('renewal_list',{workspaceId,certificationId:draft.certification_ids[0]});}}
  function begin(item:Fee|null,annual=false){isc2Amf=false;annualMode=annual;annualYears='3';annualConfirmed=false;draft=item?{...item,certification_ids:[...item.certification_ids]}:{id:'',title:'',due_on:null,amount_minor:null,currency:'USD',exponent:2,cycle_id:null,notes:null,waived:false,certification_ids:certificationId?[certificationId]:[]};amount=unitsText(draft.amount_minor,draft.exponent);paidDraft=null;remove=null;void run(loadCycles);}
  function changeLinks(id:string,checked:boolean){if(!draft)return;draft.certification_ids=checked?[...draft.certification_ids,id]:draft.certification_ids.filter(value=>value!==id);draft.cycle_id=null;void run(loadCycles);}
  function saveFee(){const item=draft;if(!item)return;void run(async()=>{const fee={...item,title:item.title.trim(),due_on:item.due_on||null,amount_minor:decimalUnits(amount,item.exponent),currency:item.currency.trim().toUpperCase(),notes:item.notes?.trim()||null,cycle_id:item.cycle_id||null};if(annualMode){if(!annualConfirmed||annualReview!==annualKey||!fee.due_on||annualDates.length!==Number(annualYears)||!fee.certification_ids.length)throw new Error('Review the annual schedule, link certifications and confirm.');const count=await invoke<number>('fee_schedule_save',{workspaceId,isc2Amf,schedule:{title:fee.title,first_due_on:fee.due_on,years:Number(annualYears),amount_minor:fee.amount_minor,currency:fee.currency,exponent:fee.exponent,certification_ids:fee.certification_ids,notes:fee.notes}});draft=null;await refresh();message=`${count} annual fees saved.`;}else{await invoke('fee_save',{workspaceId,fee});draft=null;await refresh();message='Fee saved.';}});}
  function beginPayment(fee:Fee,payment:Payment|null){paidDraft=payment?{...payment}:{id:'',fee_id:fee.id,paid_on:localCivilToday(),amount_minor:0,reference:null,notes:null};paidAmount=payment?unitsText(payment.amount_minor,fee.exponent):'';draft=null;remove=null;}
  function savePayment(fee:Fee){const item=paidDraft;if(!item)return;void run(async()=>{const value=decimalUnits(paidAmount,fee.exponent);if(value===null||value<=0)throw new Error('Enter a positive payment amount.');if(item.paid_on>localCivilToday())throw new Error('Payment date cannot be in the future.');await invoke('payment_save',{workspaceId,payment:{...item,amount_minor:value,reference:item.reference?.trim()||null,notes:item.notes?.trim()||null}});paidDraft=null;await refresh();message='Payment saved.';});}
  function deleteConfirmed(){const item=remove;if(!item)return;void run(async()=>{await invoke(item.kind==='fee'?'fee_delete':'payment_delete',{workspaceId,id:item.id});remove=null;await refresh();message='Record removed.';});}
</script>
{#snippet content()}
  <p class="muted">Record obligations and actual payments. A shared membership fee is one obligation linked to several certifications. Issuer guidance is optional; review the amount, currency, due date and linked certifications before saving.</p>
  <div class="actions"><button class="primary" disabled={busy} onclick={()=>begin(null)}>Add fee</button><button disabled={busy||draft!==null||paidDraft!==null} onclick={()=>begin(null,true)}>Plan annual fees</button><button disabled={busy} onclick={()=>run(refresh)}>Refresh</button><button disabled={busy} onclick={()=>run(async()=>{suggestions=await invoke<Fee[]>('fee_suggestions',{workspaceId,certificationId});if(!suggestions.length)message='No unrecorded fixed per-cycle fee suggestions.';})}>Suggest fees</button></div>
  <details class="settings-disclosure"><summary>Review issuer fee rules</summary>
    <p class="muted">Use saved rules from a recorded cycle to prepare a fee. Annual dates and amounts, discounts and membership coverage must be confirmed manually. Annual options can prepare a multi-year schedule. For a shared fee, link all covered certifications to one obligation. Check existing fees before adding another.</p>
    <label>Certification<select bind:value={guidanceCert} disabled={busy||certificationId!==null} onchange={()=>{guidanceCycle=null;}}><option value="">Select certification</option>{#each certs as cert (cert.id)}<option value={cert.id}>{cert.title}</option>{/each}</select></label>
    <button disabled={busy||!guidanceCert} onclick={loadGuidance}>Show saved fee rules</button>
    {#if guidanceCycle?.template}<p class="muted">{guidanceCycle.template.title} · revision {guidanceCycle.template.revision} · {guidanceCycle.starts_on} — {guidanceCycle.ends_on}</p>
      {#if records.some(item=>item.fee.certification_ids.includes(guidanceCert))}<p class="notice">Fees are already linked to this certification. Review existing obligations to avoid duplicate charges.</p>{/if}
      {#each choices as choice}<div class="record-hint"><div class="m4-full"><strong>{choice.condition}</strong><p>{choice.amount ? `${unitsText(choice.amount.minor_units,choice.amount.exponent)} ${choice.amount.currency}` : 'Amount unknown'} · {choice.cadence.replaceAll('_',' ')} · {choice.scope}</p><button disabled={busy||draft!==null||paidDraft!==null} onclick={()=>useChoice(choice)}>{choice.cadence==='annual'?'Plan annual fees':'Prepare fee'}</button></div></div>{:else}<p class="muted">No fee guidance available in the saved requirements.</p>{/each}
    {:else if guidanceCycle}<p class="muted">No saved template for this cycle.</p>{/if}
  </details>
  {#each suggestions as suggestion (suggestion.cycle_id)}<div class="record-hint"><strong>{suggestion.title}</strong><p>{money(suggestion.amount_minor,suggestion)} · Review issuer requirements and due date.</p><button disabled={busy} onclick={()=>begin(suggestion)}>Review suggestion</button></div>{/each}
  {#if draft}<form onsubmit={(e)=>{e.preventDefault();saveFee();}}><fieldset disabled={busy}>
    {#if annualMode}<h3>Annual fee schedule</h3><p class="muted">Choose the actual first due date and number of years. Each year will have one obligation with the same amount and selected certification links. No payments are recorded automatically. Check issuer rules and coverage; future fees can change.</p>{/if}
    <label>Fee name<input required maxlength="120" bind:value={draft.title}/></label>
    <div class="record-grid"><label>{annualMode?'First due date':'Due date'}<input type="date" required={annualMode} value={draft.due_on??''} oninput={(e)=>{if(draft)draft.due_on=e.currentTarget.value||null;}}/></label><label>Amount due (blank if unknown)<input inputmode="decimal" bind:value={amount}/></label><label>Currency<input required pattern="[A-Za-z]{3}" maxlength="3" bind:value={draft.currency}/></label><label>Decimal places<select bind:value={draft.exponent}>{#each [0,1,2,3,4] as n}<option value={n}>{n}</option>{/each}</select></label></div>
    {#if annualMode}<label>Annual obligations<select bind:value={annualYears}>{#each Array.from({length:10},(_,i)=>i+1) as n}<option value={String(n)}>{n}</option>{/each}</select></label>{:else}<label class="record-check"><input type="checkbox" bind:checked={draft.waived}/>Waived / not required</label>{/if}
    <details open><summary>Linked certifications</summary>{#each certs as cert (cert.id)}<label class="record-check"><input type="checkbox" checked={draft.certification_ids.includes(cert.id)} onchange={(e)=>changeLinks(cert.id,e.currentTarget.checked)}/>{cert.title}</label>{/each}</details>
    {#if annualMode}<label class="record-check"><input type="checkbox" bind:checked={isc2Amf}/>ISC2 annual membership fee, with a 90-day payment grace period from the due date</label>{/if}
    {#if !annualMode&&draft.certification_ids.length===1}<label>Renewal cycle (optional)<select value={draft.cycle_id??''} onchange={(e)=>{if(draft)draft.cycle_id=e.currentTarget.value||null;}}><option value="">Not linked</option>{#each cycles as cycle}<option value={cycle.id}>{cycle.starts_on} — {cycle.ends_on}</option>{/each}</select></label>{/if}
    <label>Notes<textarea rows="2" maxlength="20000" value={draft.notes??''} oninput={(e)=>{if(draft)draft.notes=e.currentTarget.value;}}></textarea></label>
    {#if annualMode}<div class="record-hint"><div class="m4-full"><strong>Schedule preview</strong>{#each annualDates as date (date)}<p>{date} · {amount.trim()||'Unknown amount'} {draft.currency}</p>{:else}<p class="muted">Enter a valid first due date.</p>{/each}<p class="muted">Possible duplicate fees block the entire schedule. Shared fees are saved once per year, not once per linked certification. Confirm only after reviewing existing obligations.</p><label class="record-check"><input type="checkbox" checked={annualConfirmed&&annualReview===annualKey} onchange={(e)=>{annualConfirmed=e.currentTarget.checked;annualReview=annualKey;}}/>I reviewed the dates, amount and linked certifications.</label></div></div>{/if}
    <div class="actions"><button class="primary" type="submit" disabled={annualMode&&(!annualConfirmed||annualReview!==annualKey||!annualDates.length||!draft.certification_ids.length)}>{annualMode?'Save annual schedule':'Save fee'}</button><button type="button" onclick={()=>{draft=null;}}>Cancel</button></div>
  </fieldset></form>{/if}
  {#each records as item (item.fee.id)}
    <div class="record-hint"><div class="m4-full"><strong>{item.fee.title}</strong><p class={statusClass(item)}>{status(item)}</p><p>Due: {money(item.fee.amount_minor,item.fee)} · Paid: {money(item.paid_minor,item.fee)}{#if item.fee.amount_minor!==null&&!item.fee.waived} · Remaining: {money(Math.max(0,item.fee.amount_minor-item.paid_minor),item.fee)}{/if}</p><p class="muted">{item.fee.due_on??'No due date'} · {item.fee.certification_ids.map(id=>certs.find(c=>c.id===id)?.title??id).join(', ')||'No linked certification'}</p>{#if item.amf_grace_ends_on}<p class="muted">AMF payment grace ends {item.amf_grace_ends_on}.</p>{/if}{#if item.fee.notes}<p class="record-notes">{item.fee.notes}</p>{/if}
      <div class="actions"><button disabled={busy} onclick={()=>begin(item.fee)}>Edit fee</button><button disabled={busy||item.fee.waived} onclick={()=>beginPayment(item.fee,null)}>Record payment</button><button disabled={busy} onclick={()=>{remove={kind:'fee',id:item.fee.id};}}>Delete fee</button></div>
      {#each item.payments as payment (payment.id)}<div class="setting"><span>{payment.paid_on} · {money(payment.amount_minor,item.fee)}{#if payment.reference}<small>{payment.reference}</small>{/if}{#if payment.notes}<small>{payment.notes}</small>{/if}</span><div class="actions"><button disabled={busy} onclick={()=>beginPayment(item.fee,payment)}>Edit</button><button disabled={busy} onclick={()=>{remove={kind:'payment',id:payment.id};}}>Delete</button></div></div>{/each}
      {#if paidDraft?.fee_id===item.fee.id}<form onsubmit={(e)=>{e.preventDefault();savePayment(item.fee);}}><fieldset disabled={busy}>
        <label>Paid on<input type="date" required max={localCivilToday()} bind:value={paidDraft.paid_on}/></label><label>Paid amount ({item.fee.currency})<input required inputmode="decimal" bind:value={paidAmount}/></label><label>Reference<input maxlength="500" value={paidDraft.reference??''} oninput={(e)=>{if(paidDraft)paidDraft.reference=e.currentTarget.value;}}/></label><label>Notes<textarea rows="2" maxlength="20000" value={paidDraft.notes??''} oninput={(e)=>{if(paidDraft)paidDraft.notes=e.currentTarget.value;}}></textarea></label><div class="actions"><button class="primary" type="submit">Save payment</button><button type="button" onclick={()=>{paidDraft=null;}}>Cancel</button></div>
      </fieldset></form>{/if}
      <Evidence {workspaceId} kind="fee" ownerId={item.fee.id}/>
    </div></div>
  {:else}<p class="muted">No fees recorded.</p>{/each}
  {#if remove}<div class="notice"><p>Delete this {remove.kind}? A fee with linked payments or evidence cannot be removed.</p><div class="actions"><button disabled={busy} onclick={deleteConfirmed}>Confirm deletion</button><button onclick={()=>{remove=null;}}>Cancel</button></div></div>{/if}
  {#if busy}<p role="status">Working…</p>{/if}{#if error}<p role="alert">{error}</p>{/if}{#if message}<p role="status">{message}</p>{/if}
{/snippet}
{#if standalone}
  {@render content()}
{:else}
  <details class="record-more" ontoggle={(event)=>{if(event.currentTarget.open)void run(refresh);}}>
    <summary>Payments &amp; renewal fees</summary>
    {@render content()}
  </details>
{/if}
