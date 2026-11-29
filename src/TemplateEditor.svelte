<script lang="ts">
  import { untrack } from 'svelte';
  import ProviderPolicyEditor from './ProviderPolicyEditor.svelte';
  import { policyDraft, buildPolicy } from './lib/provider-policy-editor.js';
  import { customId, decimalUnits, unitsText } from './lib/template-editor.js';
  import type { Template, Policy, Requirements } from './lib/template-types';
  let { initial, mode, busy, onSave, onCancel }: { initial: Template | null; mode: 'new' | 'fork' | 'revise' | 'manual'; busy: boolean; onSave: (template: Template) => void; onCancel: () => void } = $props();
  const original = untrack(() => initial);
  const action = untrack(() => mode);
  const req = original?.data.type === 'certification' ? original.data.requirements : null;
  const act = original?.data.type === 'activity' ? original.data : null;
  let type = $state(original?.data.type ?? 'certification');
  let certKind = $state(original?.data.type === 'certification' ? original.data.kind : 'renewable');
  let activityKind = $state(act?.kind ?? 'training');
  let title = $state(original?.title ?? (action === 'manual' ? 'Manual renewal rules' : ''));
  let provider = $state(original?.provider ?? '');
  let description = $state(original?.description ?? '');
  let effective = $state(original?.effective_on ?? '');
  let sources = $state(original?.sources.map(s => s.url).join('\n') ?? '');
  let months = $state(req?.cycle_months?.toString() ?? '');
  let cycle = $state(unitsText(req?.cycle_minimum_milli, 3));
  let annual = $state(unitsText(req?.annual_minimum_milli, 3));
  let annualPeriod = $state(req?.annual_period ?? 'unknown');
  let cadence = $state(req?.fee_cadence ?? 'unknown');
  let currency = $state(req?.fee?.currency ?? 'USD');
  let exponent = $state(String(req?.fee?.exponent ?? 2));
  let fee = $state(unitsText(req?.fee?.minor_units, req?.fee?.exponent ?? 2));
  let certUnit = $state(req?.credit_unit ?? '');
  let category = $state(act?.category ?? '');
  let hours = $state(unitsText(act?.hours_milli, 3));
  let credit = $state(unitsText(act?.official_credit_milli, 3));
  let activityUnit = $state(act?.credit_unit ?? '');
  let providerPolicy = $state(policyDraft(original?.policy));
  let error = $state('');
  const id = action === 'revise' && original ? original.id : action === 'manual' ? customId().replace('custom.', 'manual.') : customId();
  const kinds = ['course','training','conference','learning_path','lab','exam','workshop','webinar','publication','teaching','self_study','work_experience','custom'];
  const nullable = (s: string) => s.trim() || null;
  function submit() {
    error = '';
    try {
      if (!title.trim()) throw new Error('Title is required.');
      if (action === 'manual' && (type !== 'certification' || certKind !== 'renewable')) throw new Error('Manual cycle rules require a renewable certification.');
      let data: Template['data'];
      let policy: Policy | null = null;
      if (type === 'certification') {
        let requirements: Requirements | null = null;
        if (certKind === 'renewable') {
          const decimals = decimalUnits(exponent, 0, 4);
          if (decimals === null && fee.trim()) throw new Error('Fee precision is required.');
          const minor = decimalUnits(fee, decimals ?? 2);
          if (cadence === 'none' && minor !== null) throw new Error('A fee conflicts with the no-fee cadence.');
          const cycleMonths = decimalUnits(months, 0, 1200);
          if (cycleMonths === 0) throw new Error('Cycle must be at least one month.');
          requirements = { cycle_months: cycleMonths, credit_unit: nullable(certUnit), cycle_minimum_milli: decimalUnits(cycle, 3), annual_minimum_milli: decimalUnits(annual, 3), annual_period: annualPeriod, fee_cadence: cadence, fee: minor === null ? null : { minor_units: minor, currency: currency.trim().toUpperCase(), exponent: decimals ?? 2 } };
          policy = buildPolicy(providerPolicy, requirements);
        }
        data = { type, kind: certKind, requirements };
      } else {
        data = { type: 'activity', kind: activityKind, category: nullable(category), hours_milli: decimalUnits(hours, 3), official_credit_milli: decimalUnits(credit, 3), credit_unit: nullable(activityUnit) };
      }
      const origin = action === 'manual' ? null : action === 'fork' && original ? { id: original.id, revision: original.revision } : original?.derived_from ?? null;
      const template: Template = { id, revision: action === 'revise' && original ? original.revision + 1 : 1, title: title.trim(), provider: nullable(provider), effective_on: nullable(effective), sources: sources.split('\n').map(s => s.trim()).filter(Boolean).map(url => ({ url, verified_on: null })), description: nullable(description), data, policy, derived_from: origin };
      onSave(template);
    } catch (e) { error = e instanceof Error ? e.message : String(e); }
  }
</script>
<div class="template-preview template-editor">
  <h3>{action === 'manual' ? 'Manual rules for this cycle' : action === 'new' ? 'Create template' : action === 'fork' ? 'Save as custom template' : 'Create custom revision'}</h3>
  <p class="muted">{action === 'manual' ? 'These are unverified personal rules. They will be saved only with the new cycle, not in the shared catalogue.' : 'Local template only. No personal records are changed. Edited rules and source claims are unverified.'}</p>
  <label for={`${id}-type`}>Type</label><select id={`${id}-type`} bind:value={type} disabled={busy || action !== 'new'}><option value="certification">Certification</option><option value="activity">Activity</option></select>
  <label for={`${id}-title`}>Title</label><input id={`${id}-title`} bind:value={title} maxlength="120" disabled={busy} />
  <label for={`${id}-provider`}>Provider</label><input id={`${id}-provider`} bind:value={provider} maxlength="120" disabled={busy} />
  {#if type === 'certification'}
    <label for={`${id}-cert-kind`}>Validity</label><select id={`${id}-cert-kind`} bind:value={certKind} disabled={busy || action === 'manual'}>{#each ['renewable','fixed_expiry','lifetime','unknown'] as kind}<option value={kind}>{kind.replaceAll('_',' ')}</option>{/each}</select>
    {#if certKind === 'renewable'}
      <div class="template-editor-grid">
        <div><label for={`${id}-months`}>Cycle (months)</label><input id={`${id}-months`} inputmode="numeric" bind:value={months} disabled={busy} /></div>
        <div><label for={`${id}-unit`}>Credit unit</label><input id={`${id}-unit`} placeholder="CPE / CEU" bind:value={certUnit} disabled={busy} /></div>
        <div><label for={`${id}-cycle`}>Cycle minimum</label><input id={`${id}-cycle`} inputmode="decimal" bind:value={cycle} disabled={busy} /></div>
        <div><label for={`${id}-annual`}>Annual minimum</label><input id={`${id}-annual`} inputmode="decimal" bind:value={annual} disabled={busy} /></div>
      </div>
      <label for={`${id}-period`}>Annual period</label><select id={`${id}-period`} bind:value={annualPeriod} disabled={busy}>{#each ['unknown','calendar_year','anniversary','custom'] as period}<option value={period}>{period.replaceAll('_',' ')}</option>{/each}</select>
      <label for={`${id}-cadence`}>Fee cadence</label><select id={`${id}-cadence`} bind:value={cadence} disabled={busy}>{#each ['unknown','none','annual','per_cycle','custom'] as value}<option value={value}>{value.replaceAll('_',' ')}</option>{/each}</select>
      <div class="template-editor-grid"><div><label for={`${id}-fee`}>Base fee (optional)</label><input id={`${id}-fee`} inputmode="decimal" bind:value={fee} disabled={busy} /></div><div><label for={`${id}-currency`}>Currency</label><input id={`${id}-currency`} maxlength="3" bind:value={currency} disabled={busy} /></div></div>
      <label for={`${id}-exponent`}>Base fee currency decimal places</label><input id={`${id}-exponent`} inputmode="numeric" bind:value={exponent} disabled={busy} />
      <ProviderPolicyEditor bind:draft={providerPolicy} {busy} />
    {/if}
  {:else}
    <label for={`${id}-activity-kind`}>Activity type</label><select id={`${id}-activity-kind`} bind:value={activityKind} disabled={busy}>{#each kinds as kind}<option value={kind}>{kind.replaceAll('_',' ')}</option>{/each}</select>
    <label for={`${id}-category`}>Category</label><input id={`${id}-category`} bind:value={category} disabled={busy} />
    <div class="template-editor-grid"><div><label for={`${id}-hours`}>Hours</label><input id={`${id}-hours`} inputmode="decimal" bind:value={hours} disabled={busy} /></div><div><label for={`${id}-credit`}>Official credits</label><input id={`${id}-credit`} inputmode="decimal" bind:value={credit} disabled={busy} /></div></div>
    <label for={`${id}-activity-unit`}>Credit unit</label><input id={`${id}-activity-unit`} bind:value={activityUnit} disabled={busy} />
  {/if}
  <details><summary>Additional information</summary><label for={`${id}-description`}>Description</label><input id={`${id}-description`} bind:value={description} maxlength="4000" disabled={busy} /><label for={`${id}-effective`}>Effective date (optional)</label><input id={`${id}-effective`} type="date" bind:value={effective} disabled={busy} /><label for={`${id}-sources`}>Public HTTPS sources (one per line)</label><textarea id={`${id}-sources`} rows="3" bind:value={sources} disabled={busy}></textarea></details>
  <p class="muted">Blank numbers mean unknown; zero means an explicitly known zero.</p>
  {#if error}<p role="alert">{error}</p>{/if}
  <div class="actions"><button type="button" class="primary" disabled={busy} onclick={submit}>{action === 'manual' ? 'Use these rules' : 'Save template'}</button><button type="button" disabled={busy} onclick={onCancel}>Cancel</button></div>
</div>
