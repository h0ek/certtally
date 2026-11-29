<script lang="ts">
  import { invoke } from '@tauri-apps/api/core';
  import { comptiaRenewalEffect } from './lib/issuer-guidance.js';
  import { localCivilToday, displayMilli } from './lib/credit-values.js';
  import type { Template } from './lib/template-types';
  type Source = { id: string; title: string; occurred_on: string; kind: string };
  type Route = { id: string; kind: string; source_title: string; occurred_on: string; status: string; notes: string | null };
  type History = { sequence: number; activity_title: string; completed_on: string; amount_milli: number; unit: string; previous_status: string | null; status: string | null; action: string; recorded_at: string; previous_amount_milli: number | null; reason: string | null };
  type Report = { sources: Source[]; records: Route[]; claim_history: History[] };
  let { workspaceId, certificationId, cycleId, startsOn, endsOn, template, archived }: { workspaceId: string; certificationId: string; cycleId: string; startsOn: string; endsOn: string; template: Template | null; archived: boolean } = $props();
  let higherTemplate = $state('comptia.security-plus');
  let higherEvent = $state('earned');
  const comptiaCredentials = [['a-plus','A+'],['network-plus','Network+'],['security-plus','Security+'],['cysa-plus','CySA+'],['pentest-plus','PenTest+'],['securityx','SecurityX']];
  let cascade = $derived(comptiaRenewalEffect(higherTemplate, template?.id ?? null, higherEvent));
  let report = $state<Report | null>(null);
  let busy = $state(false);
  let error = $state('');
  let editing = $state(false);
  let kind = $state('exam');
  let sourceId = $state('');
  let title = $state('');
  let date = $state('');
  let notes = $state('');
  let confirmExam = $state(false);
  let removeId = $state('');
  const kinds = [['exam','Passed exam'], ['higher_credential','Another qualifying certification'], ['course','Qualifying course'], ['other','Other route']];
  const statuses = [['recorded','Recorded / not submitted'], ['submitted','Submitted'], ['confirmed','Confirmed by issuer'], ['rejected','Rejected']];
  const label = (value: string) => kinds.find(item => item[0] === value)?.[1] ?? value;
  let sources = $derived(report?.sources.filter(item => item.kind === kind) ?? []);
  async function run(action: () => Promise<void>) {
    if (busy) return;
    busy = true; error = '';
    try { await action(); } catch (e) { error = String(e); } finally { busy = false; }
  }
  const args = () => ({ workspaceId, certificationId, cycleId, asOf: localCivilToday() });
  async function refresh() {
    report = await invoke<Report>('cycle_routes_list', args());
  }
  async function change(change: Record<string, unknown>) {
    await run(async () => {
      report = await invoke<Report>('cycle_routes_change', { ...args(), change });
      editing = false; removeId = '';
    });
  }
  function begin() {
    kind = 'exam'; sourceId = ''; title = ''; date = ''; notes = ''; confirmExam = false; editing = true;
  }
  function save() {
    if (kind === 'exam' && !confirmExam) { error = 'Confirm that the exam was passed.'; return; }
    void change({ action: 'create', kind, source_id: kind === 'other' ? null : sourceId, title: kind === 'other' ? title.trim() : null, occurred_on: kind === 'other' ? date : null, status: 'recorded', notes: notes.trim() || null });
  }
</script>

{#if template?.id.startsWith('comptia.')}
  <details class="record-more"><summary>Check a CompTIA CE renewal route</summary>
    <label>Higher certification<select bind:value={higherTemplate}>{#each comptiaCredentials as entry}<option value={'comptia.'+entry[0]}>{entry[1]}</option>{/each}</select></label>
    <label>Issuer action<select bind:value={higherEvent}><option value="earned">Initially earned by exam</option><option value="renewed">Renewed existing credential</option></select></label>
    <p aria-live="polite">{cascade === 'full' ? 'Full renewal for this active lower certification. Confirm the posting in your CompTIA account.' : cascade === 'initial_exam' ? 'Full CEUs on initially passing the higher exam. Confirm that CompTIA credited the lower certification.' : cascade === 'manual_credit' ? 'The sibling certification needs separate CEU application and issuer confirmation.' : cascade === 'no_full_renewal' ? 'The matrix gives no full renewal for this pair. Check partial CEUs with CompTIA.' : 'Choose a different higher certification.'}</p>
  </details>
{/if}

<details class="record-more" ontoggle={(event) => { if (event.currentTarget.open) void run(refresh); }}>
  <summary>Alternative renewal routes &amp; credit history</summary>
  <p class="muted">A passed exam, another qualification or an approved course may support renewal. Check the issuer rules. Confirmation here does not extend the certification; record the actual renewal separately.</p>
  {#if template?.policy?.routes.length}
    <details class="record-more"><summary>Saved issuer guidance</summary>{#each template.policy.routes as route}<p>{route.description}</p>{/each}</details>
  {/if}
  {#if report}
    {#each report.records as route (route.id)}
      <div class="record-hint"><div><strong>{route.source_title}</strong><p class="muted">{label(route.kind)} · {route.occurred_on}</p>{#if route.notes}<p class="record-notes">{route.notes}</p>{/if}
        <label>Status<select value={route.status} disabled={busy || archived} onchange={(event) => change({ action: 'set_status', id: route.id, status: event.currentTarget.value })}>{#each statuses as option}<option value={option[0]}>{option[1]}</option>{/each}</select></label>
        {#if !archived}{#if removeId === route.id}<div class="actions"><button disabled={busy} onclick={() => change({ action: 'remove', id: route.id })}>Confirm removal</button><button onclick={() => { removeId = ''; }}>Cancel</button></div>{:else}<button disabled={busy} onclick={() => { removeId = route.id; }}>Remove route</button>{/if}{/if}
      </div></div>
    {:else}<p class="muted">No alternative routes recorded.</p>{/each}
    {#if editing && !archived}
      <form onsubmit={(event) => { event.preventDefault(); save(); }}><fieldset disabled={busy}>
        <label>Route<select bind:value={kind} onchange={() => { sourceId = ''; confirmExam = false; }}>{#each kinds as option}<option value={option[0]}>{option[1]}</option>{/each}</select></label>
        {#if kind === 'other'}
          <label>Description<input required maxlength="120" bind:value={title} /></label>
          <label>Actual date<input type="date" required min={startsOn} max={endsOn < localCivilToday() ? endsOn : localCivilToday()} bind:value={date} /></label>
        {:else}
          <label>Recorded source<select required bind:value={sourceId}><option value="">Choose a completed record</option>{#each sources as source (source.id)}<option value={source.id}>{source.title} · {source.occurred_on}</option>{/each}</select></label>
          {#if sources.length === 0}<p class="muted">Add the qualifying activity or certification first. Its date must fall inside this cycle.</p>{/if}
          {#if kind === 'exam'}<label class="record-check"><input type="checkbox" bind:checked={confirmExam} />The exam was passed.</label>{/if}
        {/if}
        <label>Notes / confirmation reference<textarea rows="2" maxlength="20000" bind:value={notes}></textarea></label>
        <div class="actions"><button type="submit" class="primary" disabled={busy || (kind === 'exam' && !confirmExam)}>Save route</button><button type="button" onclick={() => { editing = false; }}>Cancel</button></div>
      </fieldset></form>
    {:else if !archived}<button disabled={busy} onclick={begin}>Add alternative route</button>{/if}
    <details class="record-more"><summary>Credit change history ({report.claim_history.length})</summary>
      {#each report.claim_history as entry (entry.sequence)}
        <div class="record-hint"><div><strong>{entry.activity_title} · {entry.previous_amount_milli !== null && entry.previous_amount_milli !== entry.amount_milli ? `${displayMilli(entry.previous_amount_milli)} → ` : ''}{displayMilli(entry.amount_milli)} {entry.unit}</strong><p class="muted">{entry.action.replaceAll('_', ' ')} · {entry.previous_status ? `${entry.previous_status} → ` : ''}{entry.status ?? 'removed'} · {entry.recorded_at}</p>{#if entry.reason}<p class="record-notes">{entry.reason}</p>{/if}</div></div>
      {:else}<p class="muted">No credit history recorded.</p>{/each}
      <p class="muted">History starts at migration to schema 7; earlier claims are recorded as baseline. Correction reasons and previous amounts are recorded from schema 11 onward. This is a local audit trail, not issuer verification.</p>
    </details>
  {/if}
  <button disabled={busy} onclick={() => run(refresh)}>Refresh</button>
  {#if busy}<p role="status" class="muted">Working…</p>{/if}
  {#if error}<p role="alert">{error}</p>{/if}
</details>
