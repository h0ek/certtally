<script lang="ts">
  import { invoke } from '@tauri-apps/api/core';
  import { localCivilToday, displayMilli } from './lib/credit-values.js';
  import { decimalUnits } from './lib/template-editor.js';

  type Claim = { id: string; activity_title: string; amount_milli: number; status: string };
  type Cap = { id: string; label: string; maximum_milli: number; accepted_milli: number; excess_milli: number };
  type AnnualWindow = { starts_on: string; ends_on: string; partial: boolean; accepted_milli: number; target_milli: number; status: string };
  type ReferenceCategory = { label: string; maximum_milli: number | null; max_certifications: number | null };
  type ProviderReference = { template_id: string; source_url: string; verified_on: string; categories: ReferenceCategory[]; notes: string[] };
  type GroupProgress = { group_a_milli: number; group_b_milli: number; other_milli: number; minimum_a_milli: number; minimum_total_milli: number; status: string };
  type Report = { cross_credential_excess?: {activity:string;category:string;credentials:number;maximum:number}[]; cycle_target_milli: number | null; accepted_milli: number; annual: { review: string | null; windows: AnnualWindow[] }; caps: Cap[]; assignments: { claim_id: string; cap_id: string }[]; unclassified_accepted_milli: number; provider_reference: ProviderReference | null; group_progress: GroupProgress | null };
  type Change = { action: 'save'; id: string | null; label: string; maximum_milli: number } | { action: 'remove'; id: string } | { action: 'assign'; claim_id: string; cap_id: string | null };
  let { workspaceId, certificationId, cycleId, unit, claims, readOnly }: { workspaceId: string; certificationId: string; cycleId: string; unit: string | null; claims: Claim[]; readOnly: boolean } = $props();
  let report = $state<Report | null>(null);
  let busy = $state(false);
  let error = $state('');
  let editor = $state(false);
  let editId = $state<string | null>(null);
  let category = $state('');
  let limit = $state('');
  let classificationOnly = $state(false);
  let removingId = $state('');
  const statuses: Record<string, string> = { review_partial: 'Partial period — review required', upcoming: 'Upcoming', target_met: 'Recorded target met', below_target: 'Below recorded target', in_progress: 'In progress' };

  async function run(change?: Change) {
    if (busy || (readOnly && change)) return;
    busy = true; error = '';
    try {
      const args = { workspaceId, certificationId, cycleId, asOf: localCivilToday() };
      report = change ? await invoke<Report>('cycle_category_change', { ...args, change }) : await invoke<Report>('cycle_requirements_report', args);
      editor = false; removingId = '';
    } catch (e) { error = String(e); }
    finally { busy = false; }
  }
  function edit(cap?: Cap) {
    editor = true; editId = cap?.id ?? null; category = cap?.label ?? ''; classificationOnly = cap?.maximum_milli === Number.MAX_SAFE_INTEGER; limit = cap && !classificationOnly ? displayMilli(cap.maximum_milli) : ''; removingId = '';
  }
  async function save() {
    try {
      const value = classificationOnly ? Number.MAX_SAFE_INTEGER : decimalUnits(limit, 3, Number.MAX_SAFE_INTEGER - 1);
      if (value === null) throw new Error('Enter a category limit.');
      await run({ action: 'save', id: editId, label: category, maximum_milli: value });
    } catch (e) { error = String(e); }
  }
</script>

<details class="record-more">
  <summary>Annual requirements and category limits</summary>
  <p class="muted">Recorded accepted credits as of today. These are review aids, not an issuer compliance decision.</p>
  <button type="button" disabled={busy || readOnly} onclick={() => run()}>{report ? 'Refresh requirements' : 'Show requirements'}</button>
  {#if error}<p role="alert">{error}</p>{/if}
  {#if report}
    <p>Cycle: {displayMilli(report.accepted_milli)} / {displayMilli(report.cycle_target_milli)} {unit ?? ''}</p>
    {#if report.annual.review}<p>{report.annual.review}</p>{/if}
    {#each report.annual.windows as window (window.starts_on)}
      <div class="record-hint"><div><strong>{window.starts_on} – {window.ends_on}</strong><p>{displayMilli(window.accepted_milli)} / {displayMilli(window.target_milli)} {unit ?? ''} · {statuses[window.status] ?? window.status}</p></div></div>
    {:else}<p class="muted">No calculated annual windows.</p>{/each}
    {#if report.provider_reference}
      <details class="record-more">
        <summary>Issuer category guidance</summary>
        <p class="muted">Reference checked {report.provider_reference.verified_on}. Confirm applicability to your cycle. Classification and issuer acceptance remain manual.</p>
        {#each report.provider_reference.notes as note}<p>{note}</p>{/each}
        <p class="muted">Source: {report.provider_reference.source_url}</p>
        {#each report.provider_reference.categories as suggestion (suggestion.label)}
          <div class="record-hint">
            <div><strong>{suggestion.label}</strong><p>{suggestion.maximum_milli === null ? 'Classification only' : `Reference maximum: ${displayMilli(suggestion.maximum_milli)} ${unit ?? ''}`}{#if suggestion.max_certifications !== null} · up to {suggestion.max_certifications} certifications (manual review){/if}</p></div>
            <button type="button" disabled={busy || readOnly || !unit || report.caps.some(cap => cap.label.toLowerCase() === suggestion.label.toLowerCase())} onclick={() => { editor = true; editId = null; category = suggestion.label; classificationOnly = suggestion.maximum_milli === null; limit = suggestion.maximum_milli === null ? '' : displayMilli(suggestion.maximum_milli); removingId = ''; }}>Use category</button>
          </div>
        {/each}
      </details>
    {/if}
    {#if report.group_progress}
      <div class="record-hint">
        <div><strong>{report.provider_reference?.template_id.startsWith('isaca.') ? 'ISACA exam content requirements' : 'ISC2 group requirements'}</strong>
          <p>{report.provider_reference?.template_id.startsWith('isaca.') ? 'ECO aligned:' : 'Group A:'} {displayMilli(report.group_progress.group_a_milli)} / {displayMilli(report.group_progress.minimum_a_milli)} {unit ?? ''}</p>
          <p>{report.provider_reference?.template_id.startsWith('isaca.') ? 'Other professional development counted:' : 'Group B:'} {displayMilli(report.group_progress.group_b_milli)} {unit ?? ''}</p>
          <p>Classified total: {displayMilli(report.group_progress.group_a_milli + report.group_progress.group_b_milli)} / {displayMilli(report.group_progress.minimum_total_milli)} {unit ?? ''}</p>
          <p>Other or unclassified: {displayMilli(report.group_progress.other_milli)} {unit ?? ''}</p>
          <p>{report.group_progress.status === 'recorded_group_targets_met' ? 'Recorded group targets met' : report.group_progress.status === 'classification_needed' ? 'Review unclassified credits' : 'Group targets incomplete'}</p>
        </div>
      </div>
    {/if}
    {#each report.cross_credential_excess ?? [] as item}<p class="notice">{item.activity} is submitted or accepted for {item.credentials} certifications. The {item.category} reference permits {item.maximum}. Review the allocations.</p>{/each}
    <h4>Issuer category limits (manual, per cycle)</h4>
    <p class="muted">Use the issuer's category names and limits. These do not replace personal activity categories, prorate partial years, enforce annual category limits, or adjust accepted totals automatically.</p>
    {#each report.caps as cap (cap.id)}
      <div class="record-hint">
        <div><strong>{cap.label}</strong><p>{displayMilli(cap.accepted_milli)} {unit ?? ''}{#if cap.maximum_milli === Number.MAX_SAFE_INTEGER} · Classification only{:else} / {displayMilli(cap.maximum_milli)}{/if}{#if cap.excess_milli > 0} · Excess: {displayMilli(cap.excess_milli)}{/if}</p></div>
        <div class="actions"><button type="button" disabled={busy || readOnly} onclick={() => edit(cap)}>Edit limit</button><button type="button" disabled={busy || readOnly} onclick={() => { removingId = cap.id; editor = false; }}>Remove</button></div>
        {#if removingId === cap.id}<p>Remove this limit? Clear its claim assignments first.</p><button type="button" disabled={busy || readOnly} onclick={() => run({ action: 'remove', id: cap.id })}>Confirm removal</button><button type="button" onclick={() => { removingId = ''; }}>Cancel</button>{/if}
      </div>
    {:else}<p class="muted">No manual limits configured.</p>{/each}
    {#if editor}
      <label>Issuer category<input type="text" maxlength="120" bind:value={category} disabled={busy || readOnly} /></label>
      <label><input type="checkbox" bind:checked={classificationOnly} disabled={busy || readOnly} /> Classification only (no maximum)</label>
      {#if !classificationOnly}<label>Maximum credits<input type="text" inputmode="decimal" bind:value={limit} disabled={busy || readOnly} /></label>{/if}
      <button type="button" class="primary" disabled={busy || readOnly} onclick={save}>Save limit</button><button type="button" disabled={busy || readOnly} onclick={() => { editor = false; }}>Cancel</button>
    {:else}<button type="button" disabled={busy || readOnly || !unit} onclick={() => edit()}>Add category limit</button>{/if}
    {#if report.caps.length > 0}
      <p>Accepted credits without a limited category: {displayMilli(report.unclassified_accepted_milli)} {unit ?? ''}</p>
      {#each claims as claim (claim.id)}
        <label>{claim.activity_title} · {displayMilli(claim.amount_milli)} · {claim.status}
          <select disabled={busy || readOnly} value={report.assignments.find(a => a.claim_id === claim.id)?.cap_id ?? ''} onchange={(event) => run({ action: 'assign', claim_id: claim.id, cap_id: event.currentTarget.value || null })}>
            <option value="">No limited category assigned</option>{#each report.caps as cap (cap.id)}<option value={cap.id}>{cap.label}</option>{/each}
          </select>
        </label>
      {/each}
    {/if}
  {/if}
</details>
