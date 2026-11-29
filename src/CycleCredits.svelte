<script lang="ts">
  import { invoke } from '@tauri-apps/api/core';
  import CycleRequirements from './CycleRequirements.svelte';
  import type { Template } from './lib/template-types';
  import { localCivilToday, displayMilli } from './lib/credit-values.js';
  import { decimalUnits } from './lib/template-editor.js';
  import { candidateMatches, creditsFromHours } from './lib/eligibility-review.js';

  type Candidate = { activity_id: string; title: string; completed_on: string; source: 'official' | 'declared' | 'review_required'; suggested_milli: number | null; kind: string; provider: string | null; hours_milli: number | null; official_credit_milli: number | null; official_credit_unit: string | null; declared_credit_milli: number | null; declared_credit_unit: string | null; evidence_required: boolean | null; evidence_count: number };
  type Preview = { credit_ends_on: string; unit: string | null; cycle_target_milli: number | null; annual_target_milli: number | null; candidates: Candidate[] };
  type ClaimStatus = 'suggested' | 'submitted' | 'accepted' | 'rejected' | 'excluded';
  type Claim = { changed_source: string | null; id: string; activity_id: string; activity_title: string; completed_on: string; amount_milli: number; unit: string; status: ClaimStatus };
  type Ledger = { claims: Claim[]; totals: Record<ClaimStatus, number> };
  type Change = { action: 'review_source'; claim_id: string; expected_source: string } | { action: 'create'; activity_id: string; amount_milli: number; status: ClaimStatus } | { action: 'correct'; claim_id: string; previous_amount_milli: number; previous_status: ClaimStatus; amount_milli: number; status: ClaimStatus; reason: string };
  const statuses: ClaimStatus[] = ['suggested', 'submitted', 'accepted', 'rejected', 'excluded'];
  const label = (status: ClaimStatus) => status[0].toUpperCase() + status.slice(1);
  let { workspaceId, certificationId, cycleId, template, readOnly }: { workspaceId: string; certificationId: string; cycleId: string; template: Template | null; readOnly: boolean } = $props();
  let preview = $state<Preview | null>(null);
  let ledger = $state<Ledger | null>(null);
  let busy = $state(false);
  let error = $state('');
  let candidateId = $state('');
  let amount = $state('');
  let rate = $state('');
  let search = $state('');
  let kindFilter = $state('');
  let sourceFilter = $state('');
  let evidenceFilter = $state('');
  let newStatus = $state<ClaimStatus>('suggested');
  let editingId = $state('');
  let editedStatus = $state<ClaimStatus>('suggested');
  let editedAmount = $state('');
  let reason = $state('');
  let available = $derived((preview?.candidates ?? []).filter(candidate => !ledger?.claims.some(claim => claim.activity_id === candidate.activity_id)));
  let kinds = $derived([...new Set(available.map(candidate => candidate.kind))].sort());
  let filtered = $derived(available.filter(candidate => candidateMatches(candidate, { search, kind: kindFilter, source: sourceFilter, evidence: evidenceFilter })));
  const kindLabel = (value: string) => value.replaceAll('_', ' ');

  async function load() {
    if (busy) return;
    busy = true; error = ''; candidateId = ''; editingId = '';
    try {
      const args = { workspaceId, certificationId, cycleId };
      [preview, ledger] = await Promise.all([
        invoke<Preview>('cycle_credit_preview', { ...args, asOf: localCivilToday() }),
        invoke<Ledger>('cycle_claim_list', args),
      ]);
    } catch (e) { error = String(e); }
    finally { busy = false; }
  }

  function selectCandidate(candidate: Candidate) {
    candidateId = candidate.activity_id;
    amount = candidate.suggested_milli === null ? '' : displayMilli(candidate.suggested_milli);
    rate = ''; newStatus = 'suggested'; editingId = ''; error = '';
  }

  async function change(request: Change) {
    if (busy || readOnly) return;
    busy = true; error = '';
    try {
      ledger = await invoke<Ledger>('cycle_claim_change', { workspaceId, certificationId, cycleId, asOf: localCivilToday(), change: request });
      preview = await invoke<Preview>('cycle_credit_preview', {workspaceId, certificationId, cycleId, asOf: localCivilToday()});
      candidateId = ''; editingId = '';
    } catch (e) { error = String(e); }
    finally { busy = false; }
  }

  function beginCorrection(claim: Claim, exclude = false) {
    editingId = claim.id; candidateId = ''; error = '';
    editedStatus = exclude ? 'excluded' : claim.status;
    editedAmount = displayMilli(claim.amount_milli); reason = '';
  }

  async function saveCorrection(claim: Claim) {
    error = '';
    try {
      const value = decimalUnits(editedAmount, 3, Number.MAX_SAFE_INTEGER);
      if (value === null) throw new Error('Enter the corrected credit amount.');
      if (!reason.trim()) throw new Error('Enter a reason for the change.');
      if (value === claim.amount_milli && editedStatus === claim.status) throw new Error('No claim change to record.');
      await change({ action: 'correct', claim_id: claim.id, previous_amount_milli: claim.amount_milli, previous_status: claim.status, amount_milli: value, status: editedStatus, reason: reason.trim() });
    } catch (e) { error = String(e); }
  }

  function suggestFromHours(candidate: Candidate) {
    error = '';
    try {
      if (!preview?.unit || candidate.suggested_milli !== null || amount.trim()) throw new Error('Use an empty claim amount without a matching recorded credit amount.');
      const value = creditsFromHours(candidate.hours_milli, rate);
      amount = displayMilli(value);
      newStatus = 'suggested';
    } catch (e) { error = String(e); }
  }

  async function saveCandidate() {
    try {
      const value = decimalUnits(amount, 3, Number.MAX_SAFE_INTEGER);
      if (value === null) throw new Error('Enter the credit amount.');
      await change({ action: 'create', activity_id: candidateId, amount_milli: value, status: newStatus });
    } catch (e) { error = String(e); }
  }
</script>

<details class="record-more">
  <summary>Continuing education credits</summary>
  <p class="muted">Record credits for this cycle. Only mark a claim Accepted after the issuer confirms it. Recorded totals do not establish renewal eligibility.</p>
  {#if template?.policy?.notes.length}
    <details class="record-more"><summary>Saved eligibility and policy notes · r{template.revision}</summary><p class="muted">From this cycle's saved rules. Check applicability with the issuer before recording claims.</p><ul>{#each template.policy.notes as note}<li>{note}</li>{/each}</ul></details>
  {/if}
  <button type="button" disabled={busy} onclick={load}>{busy ? 'Loading…' : preview ? 'Refresh credits' : 'Show credits'}</button>
  {#if error}<p role="alert">{error}</p>{/if}
  {#if preview && ledger}
    <p>Cycle target: {displayMilli(preview.cycle_target_milli)} {preview.unit ?? ''}</p>
    {#if preview.annual_target_milli !== null}<p>Annual target: {displayMilli(preview.annual_target_milli)} {preview.unit ?? ''}</p>{/if}
    <div class="record-grid">
      {#each statuses as status}<div><small>{label(status)}</small><p><strong>{displayMilli(ledger.totals[status])}</strong> {preview.unit ?? ''}</p></div>{/each}
    </div>
    {#key ledger}
      <CycleRequirements {readOnly} {workspaceId} {certificationId} {cycleId} unit={preview.unit} claims={ledger.claims} />
    {/key}
    <h4>Recorded claims</h4>
    {#if preview && template?.id.startsWith('isc2.')}<p class="muted">Last eligible CPE date for these saved rules: {preview.credit_ends_on}. Confirm any AMF deadline separately.</p>{/if}
    {#if readOnly}<p class="muted">Claim editing is disabled for this cycle. Existing claims and their history remain available.</p>{/if}
    {#each ledger.claims as claim (claim.id)}
      <div class="record-hint">
        {#if claim.changed_source && !readOnly}
          {@const updated = preview?.candidates.find(c => c.activity_id === claim.activity_id)}
          <div><p role="status">The source activity changed after the last credit review.</p>
            {#if updated && updated.completed_on === claim.completed_on}
              <p class="muted">Completed {updated.completed_on} · Hours {displayMilli(updated.hours_milli)} · Official {displayMilli(updated.official_credit_milli)} {updated.official_credit_unit ?? ''} · Declared {displayMilli(updated.declared_credit_milli)} {updated.declared_credit_unit ?? ''}. Review the recorded claim amount below.</p>
              <button disabled={busy} onclick={()=>{if(claim.changed_source) void change({action:'review_source',claim_id:claim.id,expected_source:claim.changed_source});}}>Confirm updated source details</button>
            {/if}
          </div>
        {/if}
        <div><strong>{claim.activity_title}</strong>{#if ['suggested','submitted'].includes(claim.status) && !preview?.candidates.some(c => c.activity_id === claim.activity_id && c.completed_on === claim.completed_on)}<p role="status">Activity changed. Review its completion and eligibility before accepting this claim.</p>{/if}<p class="muted">{claim.completed_on} · {displayMilli(claim.amount_milli)} {claim.unit} · {label(claim.status)}</p></div>
        {#if !readOnly}
          <div class="actions">
            <button type="button" disabled={busy} onclick={() => beginCorrection(claim)}>Correct claim</button>
            {#if claim.status !== 'excluded'}<button type="button" disabled={busy} onclick={() => beginCorrection(claim, true)}>Exclude claim</button>{/if}
          </div>
          {#if editingId === claim.id}
            <form onsubmit={(event) => { event.preventDefault(); void saveCorrection(claim); }}>
              <fieldset disabled={busy}>
                <label>Corrected amount ({claim.unit})<input required type="text" inputmode="decimal" bind:value={editedAmount} oninput={() => { if (editedStatus === 'accepted') editedStatus = 'suggested'; }} /></label>
                <label>Status<select bind:value={editedStatus}>{#each statuses as status}<option value={status}>{label(status)}</option>{/each}</select></label>
                <label>Reason<textarea required maxlength="2000" rows="2" bind:value={reason}></textarea></label>
                <p class="muted">The previous amount and status remain in the audit history. Excluded claims retain their identity and category assignment but contribute no accepted credits. Confirm Accepted only with issuer evidence.</p>
                <div class="actions"><button type="submit" class="primary" disabled={busy || !reason.trim()}>Save correction</button><button type="button" onclick={() => { editingId = ''; }}>Cancel</button></div>
              </fieldset>
            </form>
          {/if}
        {/if}
      </div>
    {:else}<p class="muted">No recorded claims.</p>{/each}
    <h4>Potential credit activities</h4>
    <p class="muted">Date and unit matching only. Review issuer rules before claiming. Hours do not automatically become credits.</p>
    {#if !preview.unit}<p class="muted">A cycle with recorded credit requirements and a known unit is needed before adding claims.</p>{/if}
    {#if available.length}
      <div class="record-grid">
        <label>Search potential activities<input type="search" bind:value={search} placeholder="Title or provider" disabled={busy} /></label>
        <label>Activity type<select bind:value={kindFilter} disabled={busy}><option value="">All types</option>{#each kinds as kind}<option value={kind}>{kindLabel(kind)}</option>{/each}</select></label>
        <label>Credit source<select bind:value={sourceFilter} disabled={busy}><option value="">All sources</option><option value="official">Matching official amount</option><option value="declared">Matching declared amount</option><option value="review_required">Manual review</option></select></label>
        <label>Recorded evidence<select bind:value={evidenceFilter} disabled={busy}><option value="">Any</option><option value="present">Attachment recorded</option><option value="missing_required">Required but no attachment</option><option value="none">No attachment</option></select></label>
      </div>
      <p class="muted">Showing {filtered.length} of {available.length}. Filters are review aids and do not determine issuer eligibility.</p>
      <button type="button" disabled={busy} onclick={() => { search = ''; kindFilter = ''; sourceFilter = ''; evidenceFilter = ''; }}>Reset filters</button>
    {/if}
    {#each filtered as candidate (candidate.activity_id)}
      <div class="record-hint">
        <div><strong>{candidate.title}</strong><p class="muted">{candidate.completed_on} · {kindLabel(candidate.kind)}{candidate.provider ? ` · ${candidate.provider}` : ''}</p>
          <p>Hours: {displayMilli(candidate.hours_milli)} · Official: {displayMilli(candidate.official_credit_milli)} {candidate.official_credit_unit ?? ''} · Declared: {displayMilli(candidate.declared_credit_milli)} {candidate.declared_credit_unit ?? ''}</p>
          <p class="muted">{candidate.evidence_count} recorded attachment(s) · Evidence {candidate.evidence_required === true ? 'required' : candidate.evidence_required === false ? 'not required' : 'requirement unknown'}{candidate.evidence_required === true && !candidate.evidence_count ? ' — review missing proof' : ''}. File integrity is not checked here.</p>
          {#if candidate.suggested_milli !== null}<p>{displayMilli(candidate.suggested_milli)} {preview.unit ?? ''} · {candidate.source === 'official' ? 'Official amount' : 'Declared amount'}</p>{:else}<p class="muted">Review required — no matching credit amount.</p>{/if}
        </div>
        <button type="button" disabled={busy || readOnly || !preview.unit} onclick={() => selectCandidate(candidate)}>Record claim</button>
        {#if candidateId === candidate.activity_id}
          <label>Amount ({preview.unit})<input type="text" inputmode="decimal" bind:value={amount} disabled={busy} /></label>
          {#if candidate.suggested_milli === null && candidate.hours_milli !== null}
            <div class="record-more">
              <label>Issuer-confirmed credits per hour<input type="text" inputmode="decimal" bind:value={rate} placeholder="e.g. 1 or 0.1" disabled={busy} /></label>
              <button type="button" disabled={busy || !!amount.trim() || !preview.unit} onclick={() => suggestFromHours(candidate)}>Calculate suggested amount</button>
              <p class="muted">Use only the applicable issuer ratio. This fills the claim draft; it does not change the activity or accept credits.</p>
            </div>
          {/if}
          <label>Status<select bind:value={newStatus} disabled={busy}>{#each statuses as status}<option value={status}>{label(status)}</option>{/each}</select></label>
          <button type="button" class="primary" disabled={busy} onclick={saveCandidate}>Save claim</button>
          <button type="button" disabled={busy} onclick={() => { candidateId = ''; }}>Cancel</button>
        {/if}
      </div>
    {:else}<p class="muted">{available.length ? 'No potential activities match the selected filters.' : 'No additional completed, non-archived activities in this period as of today.'}</p>{/each}
  {/if}
</details>
