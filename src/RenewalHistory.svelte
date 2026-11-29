<script lang="ts">
  import { onMount } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import TemplateDetails from './TemplateDetails.svelte';
  import TemplateEditor from './TemplateEditor.svelte';
  import CycleCredits from './CycleCredits.svelte';
  import CycleCorrection from './CycleCorrection.svelte';
  import RenewalRoutes from './RenewalRoutes.svelte';
  import type { Template } from './lib/template-types';
  import { localCivilToday } from './lib/credit-values.js';
  import { nextCivilDay } from './lib/renewal-dates.js';
  import { renewalDateSuggestion } from './lib/issuer-guidance.js';

  type Cycle = { id: string; starts_on: string; ends_on: string; status: string; notes: string | null; template: Template | null; event: { kind: string; occurred_on: string } | null; voided: {reason: string; recorded_at: string} | null };
  type TemplateSummary = { id: string; revision: number; title: string; provider: string | null };
  type Mode = '' | 'historical' | 'current' | 'renewal';
  let { workspaceId, certificationId, issuedOn, expiresOn, archived, savedTemplate, templates, onRenewed }: { workspaceId: string; certificationId: string; issuedOn: string | null; expiresOn: string | null; archived: boolean; savedTemplate: Template | null; templates: TemplateSummary[]; onRenewed: (id: string, expiry: string | null) => void } = $props();
  let cycles = $state<Cycle[]>([]);
  let current = $derived(cycles.find(cycle => cycle.status === 'recorded'));
  let mode = $state<Mode>('');
  let starts = $state('');
  let ends = $state('');
  let notes = $state('');
  let occurred = $state('');
  let eventKind = $state('renewed');
  let source = $state('unknown');
  let availableRevisions = $state<number[]>([]);
  let catalogueTemplate = $state<Template | null>(null);
  let manualTemplate = $state<Template | null>(null);
  let manualEditing = $state(false);
  let confirmed = $state(false);
  let loaded = $state(false);
  let busy = $state(false);
  let error = $state('');
  let message = $state('');

  async function refresh() {
    cycles = await invoke<Cycle[]>('renewal_list', { workspaceId, certificationId });
    loaded = true;
  }
  async function run(action: () => Promise<void>) {
    if (busy) return;
    busy = true; error = ''; message = '';
    try { await action(); } catch (e) { error = String(e); } finally { busy = false; }
  }
  function begin(value: Mode) {
    mode = value; error = ''; message = ''; notes = ''; occurred = ''; eventKind = 'renewed'; confirmed = false;
    const latest = cycles.find(cycle => cycle.status !== 'superseded');
    starts = value === 'renewal' && current ? nextCivilDay(current.ends_on) ?? '' : value === 'current' ? (latest ? nextCivilDay(latest.ends_on) ?? '' : issuedOn ?? '') : '';
    ends = value === 'current' ? expiresOn ?? '' : '';
    availableRevisions = []; catalogueTemplate = null; manualTemplate = null; manualEditing = false;
    source = value === 'renewal' && current?.template ? 'previous' : value === 'current' && savedTemplate ? 'saved' : 'unknown';
  }
  async function chooseSource(value: string) {
    await run(async () => {
      source = value; availableRevisions = []; catalogueTemplate = null;
      manualEditing = value === 'manual' && !manualTemplate;
      if (!value.startsWith('catalogue:')) return;
      const entry = templates.find(item => `catalogue:${item.id}:${item.revision}` === value);
      if (!entry) throw new Error('Selected template is unavailable.');
      availableRevisions = await invoke<number[]>('template_revisions', { id: entry.id });
      if (!availableRevisions.includes(entry.revision)) throw new Error('Selected revision is unavailable.');
      await loadRevision(entry.id, entry.revision);
    });
  }
  async function loadRevision(id: string, revision: number) {
    catalogueTemplate = null;
    const template = await invoke<Template>('template_get', { id, revision });
    if (template.id !== id || template.revision !== revision || template.data.type !== 'certification' || template.data.kind !== 'renewable') throw new Error('Select a renewable certification revision.');
    catalogueTemplate = template;
  }
  async function chooseRevision(revision: number) {
    await run(async () => {
      const entry = templates.find(item => `catalogue:${item.id}:${item.revision}` === source);
      if (!entry || !availableRevisions.includes(revision)) throw new Error('Selected revision is unavailable.');
      await loadRevision(entry.id, revision);
    });
  }
  function ruleSelection() {
    if (source === 'saved' || source === 'previous' || source === 'unknown') return { kind: source };
    if (source === 'manual') {
      if (manualEditing || !manualTemplate) throw new Error('Complete and review the manual rules first.');
      return { kind: 'manual', template: manualTemplate };
    }
    if (!catalogueTemplate) throw new Error('Review a valid catalogue revision before saving.');
    return { kind: 'catalogue', id: catalogueTemplate.id, revision: catalogueTemplate.revision };
  }
  async function suggestRenewalEnd() {
    await run(async () => {
      if (!current) return;
      const rules = ruleSelection();
      const template = rules.kind === 'previous' ? current.template : rules.kind === 'saved' ? savedTemplate : rules.kind === 'catalogue' ? catalogueTemplate : rules.kind === 'manual' ? manualTemplate : null;
      const completionAnchor = template?.policy?.renewal_anchor === 'completion_date' && occurred > current.starts_on && occurred <= current.ends_on;
      const suggestion = renewalDateSuggestion(template, current.ends_on, occurred, completionAnchor ? occurred : undefined);
      if (suggestion && completionAnchor) starts = occurred;
      if (!suggestion || suggestion < starts) {
        message = 'No safe date suggestion. Enter the issuer-confirmed dates; early or overlapping renewal periods need manual review.';
        return;
      }
      ends = suggestion;
      message = 'Suggested expiry from the selected rules. Verify both cycle dates with the issuer before saving.';
    });
  }
  async function save() {
    await run(async () => {
      if (!starts || !ends || ends < starts) throw new Error('Enter a valid cycle date range.');
      const input = { starts_on: starts, ends_on: ends, notes: notes.trim() || null };
      const rules = ruleSelection();
      if (mode === 'renewal') {
        if (!current || !occurred || !confirmed) throw new Error('Confirm the actual renewal and its date.');
        const expiry = await invoke<string|null>('renewal_record_event', { workspaceId, certificationId, request: { input, previous_id: current.id, event_kind: eventKind, occurred_on: occurred, rules } });
        if (expiry) onRenewed(certificationId,expiry);
      } else if (mode === 'historical' || mode === 'current') {
        await invoke('renewal_record_cycle', { workspaceId, certificationId, request: { input, current: mode === 'current', rules } });
      } else return;
      mode = ''; message = 'Renewal history saved.';
      loaded = false;
      await refresh();
    });
  }
  onMount(() => { void run(refresh); });
</script>

<section class="record-more" aria-label="Renewal history">
  <h3>Renewal history</h3>
  {#each cycles as cycle (cycle.id)}
    <div class="record-hint">
      <div>
        <strong>{cycle.starts_on} – {cycle.ends_on}</strong>
        <p class="muted">{cycle.status === 'recorded' ? 'Recorded current cycle' : cycle.status === 'renewed' ? 'Renewed' : cycle.status === 'closed' ? 'Historical' : cycle.status === 'superseded' ? 'Voided' : cycle.status}</p>
        {#if cycle.voided}<p class="muted">Voided {cycle.voided.recorded_at}. Linked records are retained for review.</p><p class="record-notes">{cycle.voided.reason}</p>{/if}
        {#if cycle.event}<p>{cycle.status === 'superseded' ? 'Voided event · ' : ''}{cycle.event.kind === 'reinstated' ? 'Reinstated' : 'Renewed'} on {cycle.event.occurred_on}</p>{/if}
        {#if cycle.notes}<p class="record-notes">{cycle.notes}</p>{/if}
        {#key `${cycle.starts_on}:${cycle.ends_on}`}
          <CycleCredits {workspaceId} {certificationId} cycleId={cycle.id} template={cycle.template} readOnly={archived || cycle.status === 'superseded'} />
          <RenewalRoutes {workspaceId} {certificationId} cycleId={cycle.id} startsOn={cycle.starts_on} endsOn={cycle.ends_on} template={cycle.template} archived={archived || cycle.status === 'superseded'} />
        {/key}
        <CycleCorrection {workspaceId} {certificationId} cycleId={cycle.id} startsOn={cycle.starts_on} endsOn={cycle.ends_on} status={cycle.status} archived={archived || cycle.status === 'superseded'} onCorrected={async (expiry, updateExpiry) => { if (updateExpiry) onRenewed(certificationId, expiry); await refresh(); }} />
        {#if cycle.template}<details class="record-more"><summary>Saved requirements · {cycle.template.title} (r{cycle.template.revision})</summary><TemplateDetails template={cycle.template} /></details>{:else}<p class="muted">Requirements not recorded.</p>{/if}
      </div>
    </div>
  {:else}
    <p class="muted">{loaded ? 'No renewal periods recorded.' : 'Renewal history unavailable or loading.'}</p>
  {/each}
  {#if mode && !archived}
    <form onsubmit={(event) => { event.preventDefault(); void save(); }}>
      <fieldset disabled={busy}>
        <h4>{mode === 'renewal' ? 'Record confirmed renewal' : mode === 'current' ? 'Record current cycle' : 'Add historical cycle'}</h4>
        <p class="muted">Enter actual dates from the issuer. Periods use inclusive dates and must not overlap.</p>
        {#if (source === 'saved' && savedTemplate?.id === 'eccouncil.ceh') || catalogueTemplate?.id === 'eccouncil.ceh' || (source === 'previous' && current?.template?.id === 'eccouncil.ceh')}<p class="muted">Enter the three-year ECE reporting period here. Record the annual certificate expiration separately in certification details.</p>{/if}
        <div class="record-grid">
          <label>Cycle starts<input type="date" required min={issuedOn ?? '0001-01-01'} max="9999-12-31" bind:value={starts} /></label>
          <label>Cycle ends<input type="date" required min={starts || '0001-01-01'} max="9999-12-31" bind:value={ends} readonly={mode === 'current' && !(source === 'saved' && savedTemplate?.id === 'eccouncil.ceh') && catalogueTemplate?.id !== 'eccouncil.ceh'} /></label>
          {#if mode === 'renewal'}
            <label>Action<select bind:value={eventKind}><option value="renewed">Renewed</option><option value="reinstated">Reinstated</option></select></label>
            <label>Actual confirmation date<input type="date" required max={ends && ends < localCivilToday() ? ends : localCivilToday()} bind:value={occurred} /></label>
          {/if}
        </div>
        <label>Rules for this cycle<select value={source} onchange={(event) => { void chooseSource(event.currentTarget.value); }}>
          <option value="unknown">Unknown / not recorded</option>
          <option value="manual">Enter manual rules for this cycle</option>
          {#if savedTemplate}<option value="saved">Saved certification template · r{savedTemplate.revision}</option>{/if}
          {#if mode === 'renewal' && current?.template}<option value="previous">Previous cycle rules · r{current.template.revision}</option>{/if}
          {#each templates as template (template.id)}<option value={`catalogue:${template.id}:${template.revision}`}>{template.title} · r{template.revision}</option>{/each}
        </select></label>
        {#if source === 'manual'}
          {#if manualEditing}
            <TemplateEditor initial={manualTemplate} mode="manual" {busy} onSave={(template) => { manualTemplate = template; manualEditing = false; }} onCancel={() => { manualEditing = false; if (!manualTemplate) source = 'unknown'; }} />
          {:else if manualTemplate}
            <details class="record-more" open><summary>Review manual rules</summary><TemplateDetails template={manualTemplate} /></details>
            <button type="button" onclick={() => { manualEditing = true; }}>Edit manual rules</button>
          {/if}
        {/if}
        {#if source.startsWith('catalogue:')}
          {#if availableRevisions.length}
            <label>Catalogue revision<select value={catalogueTemplate?.revision ?? ''} onchange={(event) => { void chooseRevision(Number(event.currentTarget.value)); }}><option value="" disabled>Choose a renewable revision</option>{#each availableRevisions as revision (revision)}<option value={revision}>r{revision}{revision === availableRevisions[0] ? ' (latest)' : ''}</option>{/each}</select></label>
          {/if}
          {#if catalogueTemplate}<details class="record-more"><summary>Review selected rules · r{catalogueTemplate.revision}</summary><TemplateDetails template={catalogueTemplate} /></details>{/if}
        {/if}
        {#if mode === 'renewal'}<button type="button" disabled={busy || source === 'unknown' || (source === 'manual' && (manualEditing || !manualTemplate)) || (source.startsWith('catalogue:') && !catalogueTemplate)} onclick={suggestRenewalEnd}>Suggest expiration from rules</button>{/if}
        <p class="muted">Choose the applicable template revision or enter cycle-specific manual rules. Rules are saved with this period; they do not confirm eligibility or modify previous periods.</p>
        <label>Notes (optional)<textarea rows="2" maxlength="20000" bind:value={notes}></textarea></label>
        {#if mode === 'renewal'}<label class="record-check"><input type="checkbox" bind:checked={confirmed} />The issuer confirmed the renewal and new expiration date.</label>{/if}
        <div class="actions"><button class="primary" type="submit" disabled={busy || (source === 'manual' && (manualEditing || !manualTemplate)) || (source.startsWith('catalogue:') && !catalogueTemplate) || (mode === 'renewal' && !confirmed)}>Save {mode === 'renewal' ? 'renewal' : 'cycle'}</button><button type="button" onclick={() => { mode = ''; }}>Cancel</button></div>
      </fieldset>
    </form>
  {:else if !archived}
    <div class="actions">
      <button disabled={busy || !loaded} onclick={() => begin('historical')}>Add historical cycle</button>
      {#if current}<button class="primary" disabled={busy || !loaded} onclick={() => begin('renewal')}>Record renewal</button>{:else}<button class="primary" disabled={busy || !loaded || !expiresOn} onclick={() => begin('current')}>Record current cycle</button>{/if}
      <button disabled={busy} onclick={() => run(refresh)}>Refresh</button>
    </div>
    {#if !current && !expiresOn}<p class="muted">Set the actual certification expiry before recording a current cycle.</p>{/if}
  {/if}
  {#if busy}<p role="status" class="muted">Working…</p>{/if}
  {#if error}<p role="alert">{error}</p>{/if}
  {#if message}<p role="status">{message}</p>{/if}
</section>
