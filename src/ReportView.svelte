<script lang="ts">
  import { onMount } from 'svelte';
  import ReportTable from './ReportTable.svelte';
  import ActivityTransfer from './ActivityTransfer.svelte';
  import EvidenceReview from './EvidenceReview.svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { RefreshCw, Download } from '@lucide/svelte';
  import { localCivilToday } from './lib/credit-values.js';
  import { matchesReportRow, progressPercent, learningBars, minorUnitsDisplay } from './lib/report-values.js';
  import { expiryReminder, dashboardReminders, certificationReminders } from './lib/reminders.js';

  type Table = { name: string; columns: string[]; rows: (string | null)[][] };
  type Snapshot = { workspace: string; as_of: string; year: number | null; tables: Table[] };
  let { workspaceId, dashboard = false, showReminders = true, renewalWindow = 90 }: {workspaceId: string; dashboard?: boolean; showReminders?: boolean; renewalWindow?: number} = $props();
  let data = $state<Snapshot | null>(null);
  type ExpiryRecord = {archived: boolean; issued_on: string | null; expires_on: string | null; kind: string};
  let expiryRecords = $state<ExpiryRecord[] | null>(null);
  let reminderError = $state('');
  let busy = $state(false);
  let exporting = $state(false);
  let error = $state('');
  let message = $state('');
  let yearInput = $state('');
  let search = $state('');
  let section = $state('');
  const emptyFilters = () => ({provider: '', certification: '', status: '', from: '', to: ''});
  let filters = $state(emptyFilters());
  let appliedFilters = $state(emptyFilters());
  let tables = $derived((data?.tables ?? []).filter(table => !section || table.name === section));

  let reminders = $derived([...certificationReminders(expiryRecords ?? [], data?.as_of ?? '', renewalWindow), ...dashboardReminders(data?.tables.find(table => table.name === 'Overview')?.rows ?? []).filter(item => item.metric !== 'Expired certifications' && item.metric !== 'Expiring within 90 days')]);

  async function load() {
    if (busy || exporting) return;
    busy = true;
    error = '';
    message = '';
    data = null;
    expiryRecords = null;
    reminderError = '';
    try {
      const year = yearInput.trim() === '' ? null : Number(yearInput);
      if (year !== null && (!/^\d{1,4}$/.test(yearInput.trim()) || !Number.isInteger(year) || year < 1 || year > 9999)) throw new Error('Enter a year from 1 to 9999.');
      const selectedFilters = $state.snapshot(filters);
      data = dashboard
        ? await invoke<Snapshot>('report_snapshot', {workspaceId, asOf: localCivilToday(), year, overviewOnly: true})
        : await invoke<Snapshot>('report_filtered', {workspaceId, asOf: localCivilToday(), year, filters: selectedFilters});
      if (dashboard && showReminders) {
        try { expiryRecords = await invoke<ExpiryRecord[]>('certification_list', {workspaceId}); }
        catch { reminderError = 'Could not load certification reminders. Refresh to retry.'; }
      }
      appliedFilters = selectedFilters;
      if (section && !data.tables.some(t => t.name === section)) section = '';
    } catch (e) { error = String(e); }
    finally { busy = false; }
  }

  async function exportReport(format: string) {
    if (!data || busy || exporting || (format === 'csv' && !section)) return;
    exporting = true;
    error = '';
    message = '';
    try {
      const saved = await invoke<boolean>('report_filtered_export', {workspaceId, options: {as_of: data.as_of, year: data.year, format, section: section || null, search: search.trim(), filters: $state.snapshot(appliedFilters)}});
      if (saved) message = 'Report exported.';
    } catch (e) {error = String(e);}
    finally {exporting = false;}
  }

  onMount(() => {void load();});
</script>

{#if dashboard}
  <div class="record-heading"><p class="muted">{data ? `As of ${data.as_of}` : 'Local workspace overview'}</p><button disabled={busy} onclick={load}><RefreshCw size={16}/>Refresh</button></div>
{:else}
  <section>
    <h2>Reports & analytics</h2>
    <div class="report-controls">
      <label>Year (dated records)<input type="text" inputmode="numeric" maxlength="4" placeholder="All years" bind:value={yearInput} /></label>
      <label>Section<select bind:value={section}><option value="">All sections</option>{#each data?.tables ?? [] as table}<option value={table.name}>{table.name}</option>{/each}</select></label>
      <label>Search records<input type="search" maxlength="200" placeholder="Search all visible fields" bind:value={search}/></label>
    </div>
    <details><summary>Advanced record filters</summary>
      <div class="report-controls">
        <label>Provider<input maxlength="200" bind:value={filters.provider}/></label>
        <label>Certification<input maxlength="200" bind:value={filters.certification}/></label>
        <label>Status<input maxlength="200" placeholder="e.g. accepted" bind:value={filters.status}/></label>
        <label>Record date from<input type="date" bind:value={filters.from}/></label>
        <label>Record date to<input type="date" bind:value={filters.to}/></label>
      </div>
      <p class="muted">Learning totals include each matching activity once across linked credentials and claims. Spending includes payments linked through a fee or cycle, counted once per currency. Other sections use their displayed fields. Apply the filters to refresh the report and its export.</p>
      <button disabled={busy || exporting} onclick={()=>{filters=emptyFilters();void load();}}>Clear advanced filters</button>
    </details>
    <div class="actions"><button class="primary" disabled={busy || exporting} onclick={load}><RefreshCw size={16}/>Apply / refresh</button><button disabled={!data || !tables.length || busy || exporting} onclick={()=>exportReport('md')}><Download size={16}/>Markdown</button><button disabled={!data || !tables.length || busy || exporting} onclick={()=>exportReport('json')}>JSON</button><button disabled={!data || !tables.length || busy || exporting || !section} onclick={()=>exportReport('csv')}>CSV</button></div>
    <p class="muted">CSV exports one selected section. JSON and Markdown export the selected sections and matching rows. Overview, certificates, cycles, annual requirements, issuer category limits, fees and evidence are not restricted by the year filter. Exports contain personal records, not evidence files or a restorable backup.</p>
    {#if data}<p class="muted">As of {data.as_of} · Year filter: {data.year ?? 'All'}{Object.values(appliedFilters).some(Boolean) ? ' · Advanced record filters applied' : ''}</p>{/if}
  </section>
{/if}
{#if !dashboard}<ActivityTransfer {workspaceId} onImported={()=>{void load();}} /><EvidenceReview {workspaceId}/>{/if}
{#if data && tables.length === 0}<p class="muted">No report sections match the selected filters.</p>{/if}
{#if error}<p class="notice" role="alert">{error}</p>{/if}
{#if message}<p role="status">{message}</p>{/if}
{#if busy}<p class="muted" role="status">Loading report…</p>{/if}
{#if dashboard && showReminders && reminderError}<p class="notice" role="alert">{reminderError}</p>{/if}
{#if dashboard && showReminders && data && reminders.length}
  <section class="dashboard-reminders" aria-label="Reminders"><h2>Needs attention</h2><ul>{#each reminders as reminder}<li><strong class={reminder.severity === 'urgent' ? 'm4-danger' : 'm4-warning'}>{reminder.count}</strong> {reminder.label}</li>{/each}</ul><p class="muted">Review the corresponding records. These reminders do not establish issuer compliance.</p></section>
{/if}
{#each tables as table (table.name)}
  {#if dashboard && table.name === 'Overview'}
    <div class="report-metrics">
      {#each table.rows as row}<section><p class="muted">{row[0]}</p><strong>{row[1] ?? '—'}</strong></section>{/each}
    </div>
  {:else if dashboard && table.name === 'Learning hours this year'}
    {@const summary = table.rows[0]}
    <section><h2>{table.name}</h2>
      {#if summary}<div class="report-summary"><div><strong>{summary[1] ?? '—'}</strong><span>Known hours</span></div><div><strong>{summary[0] ?? '—'}</strong><span>Completed activities</span></div><div><strong>{summary[2] ?? '—'}</strong><span>Missing duration</span></div></div>{/if}
      <p class="muted">Each completed activity is counted once, independently of CPE claims. Archived historical activities are included.</p>
    </section>
  {:else if dashboard && table.name === 'Spending this year'}
    <section><h2>{table.name}</h2>
      {#if table.rows.length}<div class="report-summary">{#each table.rows as row}<div><strong>{row[2]} {row[0]}</strong><span>{row[3]} payment(s) · {row[1]} decimal places</span></div>{/each}</div>{:else}<p class="muted">No recorded payments this year.</p>{/if}
      <p class="muted">Recorded payments as of today; currencies and precisions are not combined.</p>
    </section>
  {:else if dashboard && table.name === 'Fees needing attention'}
    <section><h2>{table.name}</h2>
      {#each table.rows.slice(0, 100) as row}<div class="report-progress"><div class="record-heading"><strong>{row[0]}</strong><span>{row[1]}</span></div><p>Paid: {minorUnitsDisplay(row[4],row[5]) ?? 'Unknown'} / {minorUnitsDisplay(row[3],row[5]) ?? 'Unknown'} {row[2] ?? ''}</p></div>{:else}<p class="muted">No dated fee obligations need attention within 30 days.</p>{/each}
      {#if table.rows.length > 100}<p class="muted">Showing 100 of {table.rows.length}. See Reports for all entries.</p>{/if}
    </section>
  {:else if dashboard && table.name === 'Current renewal progress'}
    <section><h2>{table.name}</h2><p class="muted">Recorded accepted credits only. Annual requirements, category limits and issuer approval must be reviewed separately.</p>
      {#each table.rows as row}
        {@const percent = progressPercent(row[3], row[4])}
        {@const expiry = expiryReminder(row[1], data?.as_of ?? '', renewalWindow)}
        <div class="report-progress"><div class="record-heading"><strong>{row[0]}</strong><span>{row[3] ?? '—'} / {row[4] ?? '—'} {row[2] ?? ''}</span></div>
          {#if percent !== null}<progress max="100" value={percent} aria-label={`Accepted credits for ${row[0]}`}></progress>{:else}<p class="muted">No current measurable target.</p>{/if}
          {#if showReminders && expiry && expiry.severity !== 'normal'}<p class={expiry.severity === 'urgent' ? 'm4-danger' : 'm4-warning'}>{expiry.label}</p>{/if}
          <p class="muted">Expires: {row[1] ?? 'Unknown'} · Suggested: {row[5] ?? '—'} · Submitted: {row[6] ?? '—'}</p>
        </div>
      {:else}<p class="muted">No renewable certifications recorded.</p>{/each}
    </section>
  {:else if dashboard && table.name === 'Renewal readiness'}
    <section><h2>{table.name}</h2><p class="muted">Recorded checks only, not issuer approval. Proof counts check attachment records, not file integrity. Review all issuer rules before renewing.</p>
      {#each table.rows as row}
        <div class="report-progress">
          <div class="record-heading"><strong>{row[0]}</strong><span>{row[4] ?? 'No current cycle'}</span></div>
          <p>{row[8]}{#if row[5] !== null} · {row[6] ?? '—'} / {row[7] ?? '—'} {row[5]}{/if}</p>
          <p class="muted">{row[9]} · {row[10]}</p>
          <p class="muted">{row[12]}{#if row[13] !== null} · Due: {row[13]} · Undated: {row[14]} · Future: {row[15]}{/if}</p>
          <p class="muted">Missing required proof records: {row[11] ?? '—'} · Pending claims: {row[17] ?? '—'} · Confirmed alternative routes: {row[16] ?? '—'}</p>
        </div>
      {:else}<p class="muted">No renewable certifications recorded.</p>{/each}
    </section>
  {:else}
    {@const rows = table.rows.filter(row => matchesReportRow(row, search))}
    <section>
      <h2>{table.name}</h2>
      {#if table.name === 'Renewal readiness'}<p class="muted">Current cycle checks as of the report date, independent of the year filter. Attachment presence is not integrity verification; recorded fees and routes do not establish issuer approval.</p>{/if}
      {#if rows.length}
        {#if ['Learning by year', 'Learning by month', 'Learning by type', 'Learning by category'].includes(table.name)}
          <div class="report-year-bars">
            {#each learningBars(rows) as bar}
              <div class="report-progress"><div class="record-heading"><span>{bar.year}</span><strong>{bar.hours} h</strong></div><progress max="100" value={bar.percent} aria-label={`Known learning hours: ${bar.year}`}></progress></div>
            {/each}
          </div>
          <p class="muted">Known learning hours only; bars show known values from the first 20 matching groups, relative to the largest displayed value. Exact totals are listed below.</p>
        {/if}
        {#if table.name === 'Declared learning credits by unit'}<p class="muted">Self-declared activity credits, not issuer acceptance. They may overlap official credits and must not be added to them.</p>{/if}
        {#key search}<ReportTable name={table.name} columns={table.columns} {rows}/>{/key}
      {:else}<p class="muted">No matching records.</p>{/if}
    </section>
  {/if}
{/each}
