<script lang="ts">
  import { invoke } from '@tauri-apps/api/core';

  type Correction = {sequence: number; previous_starts_on: string; previous_ends_on: string; starts_on: string; ends_on: string; reason: string; recorded_at: string};
  let {workspaceId, certificationId, cycleId, startsOn, endsOn, status, archived, onCorrected}: {workspaceId: string; certificationId: string; cycleId: string; startsOn: string; endsOn: string; status: string; archived: boolean; onCorrected: (expiry: string | null, updateExpiry: boolean) => Promise<void>} = $props();
  let expanded = $state(false);
  let mode = $state<'dates' | 'void' | ''>('');
  let originalStatus = $state('');
  let busy = $state(false);
  let error = $state('');
  let message = $state('');
  let history = $state<Correction[]>([]);
  let loaded = $state(false);
  let originalStart = $state('');
  let originalEnd = $state('');
  let start = $state('');
  let end = $state('');
  let reason = $state('');
  let confirmed = $state(false);

  async function load() {
    history = await invoke<Correction[]>('renewal_corrections',{workspaceId,certificationId,cycleId});
    loaded = true;
  }
  async function toggle() {
    expanded = !expanded;
    if (!expanded || busy) return;
    busy = true; error = ''; loaded = false;
    try { await load(); } catch(e) { error = String(e); } finally { busy = false; }
  }
  function begin(next: 'dates' | 'void') {
    originalStart = startsOn; originalEnd = endsOn; originalStatus = status;
    start = startsOn; end = endsOn; reason = ''; confirmed = false; mode = next; message = ''; error = '';
  }
  async function save() {
    if (busy || !confirmed || archived || !mode || !reason.trim()) return;
    const isVoid = mode === 'void';
    if (!isVoid && (!start || !end || start > end || (start === originalStart && end === originalEnd))) { error = 'Enter changed dates.'; return; }
    busy = true; error = ''; message = '';
    try {
      const before = {previous_starts_on:originalStart,previous_ends_on:originalEnd,reason:reason.trim()};
      const expiry = isVoid
        ? (await invoke<{expiry:string|null}>('renewal_void_cycle',{workspaceId,certificationId,cycleId,request:{...before,previous_status:originalStatus}})).expiry
        : await invoke<string | null>('renewal_correct_dates',{workspaceId,certificationId,cycleId,request:{...before,starts_on:start,ends_on:end}});
      mode = ''; message = isVoid ? 'Cycle voided.' : 'Correction saved. Review annual requirements and fee dates.';
      try { await onCorrected(expiry, isVoid || expiry !== null); await load(); } catch(e) { loaded = false; error = `Saved, but refresh failed: ${String(e)}`; }
    } catch(e) { error = String(e); } finally { busy = false; }
  }
</script>

<div class="record-more">
  <button type="button" aria-expanded={expanded} disabled={busy} onclick={toggle}>{expanded ? 'Hide cycle corrections' : 'Cycle corrections'}</button>
  {#if expanded}
    <h4>Correction history</h4>
    {#each history as item (item.sequence)}
      <div class="record-hint"><div><strong>{item.previous_starts_on} – {item.previous_ends_on} → {item.starts_on} – {item.ends_on}</strong><p class="muted">{item.recorded_at}</p><p class="record-notes">{item.reason}</p></div></div>
    {:else}
      {#if loaded}<p class="muted">No recorded corrections.</p>{/if}
    {/each}
    {#if history.length === 1000}<p class="muted">Showing latest 1,000 corrections. Full history is included in workspace export and backup.</p>{/if}
    {#if mode && !archived}
      <form onsubmit={(e)=>{e.preventDefault(); void save();}}>
        <fieldset disabled={busy}>
          {#if mode === 'dates'}
          <div class="record-grid"><label>Correct start date<input type="date" required max="9999-12-31" min="0001-01-01" bind:value={start} onchange={()=>{confirmed=false;}} /></label><label>Correct end date<input type="date" required min={start || '0001-01-01'} max="9999-12-31" bind:value={end} onchange={()=>{confirmed=false;}} /></label></div>
          <p class="muted">Saved credits, rules, routes and fees remain linked. Corrections can change annual reporting boundaries.</p>
          {:else}
          <p class="muted">Voiding removes this period from renewal progress and keeps its linked records for review. If this was the latest recorded renewal, it restores the previous confirmed period. Review any open fees before continuing.</p>
          {/if}
          <label>Reason<textarea required maxlength="2000" rows="2" bind:value={reason}></textarea></label>
          <label class="record-check"><input type="checkbox" bind:checked={confirmed} />{mode === 'void' ? 'I confirm this period was recorded in error.' : 'I verified the corrected dates.'}</label>
          <div class="actions"><button class="primary" type="submit" disabled={busy || !confirmed || !reason.trim()}>{mode === 'void' ? 'Void cycle' : 'Save correction'}</button><button type="button" onclick={()=>{mode='';}}>Cancel</button></div>
        </fieldset>
      </form>
    {:else if !archived && loaded}
      <div class="actions">
        <button type="button" disabled={busy} onclick={()=>begin('dates')}>Correct dates</button>
        {#if status === 'recorded' || status === 'closed'}<button type="button" disabled={busy} onclick={()=>begin('void')}>Void cycle</button>{/if}
      </div>
    {/if}
    {#if error}<p role="alert">{error}</p>{/if}
    {#if message}<p role="status">{message}</p>{/if}
  {/if}
</div>
