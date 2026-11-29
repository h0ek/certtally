<script lang="ts">
  import { invoke } from '@tauri-apps/api/core';
  import { Download, Upload } from '@lucide/svelte';
  type Entry = { record: {id: string; title: string; kind: string; status: string; completed_on: string | null}; category: string | null };
  type Pack = {format: string; version: number; entries: Entry[]; omitted_awards: number};
  type Counts = {inserted: number; unchanged: number; new_categories: number};
  type Preview = {pack: Pack; result: Counts};
  let {workspaceId, onImported}: {workspaceId: string; onImported: () => void} = $props();
  let preview = $state<Preview | null>(null);
  let busy = $state(false);
  let error = $state('');
  let message = $state('');
  async function pick() {
    if (busy) return;
    busy = true; error = ''; message = ''; preview = null;
    try {preview = await invoke<Preview | null>('activity_transfer_pick', {workspaceId});}
    catch(e) {error = String(e);} finally {busy = false;}
  }
  async function importPack() {
    if (busy || !preview) return;
    busy = true; error = ''; message = '';
    try {
      const result = await invoke<Counts>('activity_transfer_import', {workspaceId, pack: $state.snapshot(preview.pack)});
      preview = null;
      message = `Imported ${result.inserted} activities; ${result.unchanged} unchanged; ${result.new_categories} new categories.`;
      onImported();
    } catch(e) {error = String(e);} finally {busy = false;}
  }
  async function exportPack(format: 'json' | 'csv') {
    if (busy) return;
    busy = true; error = ''; message = '';
    try {if (await invoke<boolean>('activity_transfer_export', {workspaceId, format})) message = `Activity ${format.toUpperCase()} exported.`;}
    catch(e) {error = String(e);} finally {busy = false;}
  }
</script>
<section>
  <h2>Activity data exchange</h2>
  <p class="muted">Transfer ordinary activity records in versioned JSON or UTF-8 CSV. Both formats preserve activity IDs and category names. Existing IDs are never overwritten. Certificate award activities, claims and evidence files are not included; use a workspace backup for those. Related certification IDs must exist in the destination. Exports contain personal data and are not encrypted.</p>
  <div class="actions"><button disabled={busy} onclick={pick}><Upload size={16}/>Import JSON / CSV</button><button disabled={busy} onclick={()=>exportPack('json')}><Download size={16}/>Export JSON</button><button disabled={busy} onclick={()=>exportPack('csv')}><Download size={16}/>Export CSV</button></div>
  <details><summary>CSV format</summary><p class="muted">Required columns: title, kind, status. Optional columns include provider, started_on, completed_on, hours_milli, official_credit_milli, official_credit_unit, claimed_credit_milli, claimed_credit_unit, category, notes. Dates use YYYY-MM-DD. Quantities use integer thousandths (1500 = 1.5). Kinds and statuses use the internal record values (e.g. course, completed). Empty optional cells represent unknown values. Re-importing the same CSV data is idempotent; existing manually created records may still represent the same event. CertTally exports include a reserved certtally_csv_v1 column for reversible text escaping (including formula-like cells and literal apostrophes). Keep it intact for re-import. For exact data transfer use the original export, not a copy re-saved by a spreadsheet. Formula escaping reduces spreadsheet risks but cannot guarantee safe behavior in every spreadsheet application. CSV does not include the number of omitted certificate award activities.</p><pre>title,kind,status,completed_on,hours_milli,category
Example course,course,completed,2026-01-15,1500,Learning</pre></details>
  {#if error}<p class="notice" role="alert">{error}</p>{/if}
  {#if message}<p role="status">{message}</p>{/if}
  {#if preview}
    <h3>Import preview</h3>
    <p>{preview.result.inserted} new activities · {preview.result.unchanged} unchanged · {preview.result.new_categories} new categories</p>
    {#if preview.pack.omitted_awards}<p class="muted">Source export omitted {preview.pack.omitted_awards} certificate award activities.</p>{/if}
    <div class="report-table-wrap"><table class="report-table"><thead><tr><th scope="col">Activity</th><th scope="col">Type</th><th scope="col">Status</th><th scope="col">Completed</th><th scope="col">Category</th></tr></thead><tbody>{#each preview.pack.entries.slice(0,100) as entry}<tr><td>{entry.record.title}</td><td>{entry.record.kind}</td><td>{entry.record.status}</td><td>{entry.record.completed_on ?? '—'}</td><td>{entry.category ?? '—'}</td></tr>{/each}</tbody></table></div>
    {#if preview.pack.entries.length > 100}<p class="muted">Showing 100 of {preview.pack.entries.length} entries.</p>{/if}
    <div class="actions"><button class="primary" disabled={busy} onclick={importPack}>Confirm import</button><button disabled={busy} onclick={()=>preview=null}>Cancel</button></div>
  {/if}
</section>
