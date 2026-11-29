<script lang="ts">
  import DraftEvidence from './DraftEvidence.svelte';
  let draftTypes = $state<string[]>([]);
  let draftToken = $state<string|null>(null);
  let pickingFiles = $state(false);
  import Evidence from './Evidence.svelte';
  import { browseRecords, possibleDuplicates, providerOptions } from './lib/record-browser.js';
  import { onMount, tick } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { Plus, Search, BookOpen, ArrowLeft } from '@lucide/svelte';
  import type { Template } from './lib/template-types';
  import { decimalUnits, unitsText } from './lib/template-editor.js';
  import { activityDefaults, creditPair, creditsFromHours } from './lib/activity-values.js';

  type Activity = {
    id: string; title: string; provider: string | null; kind: string; status: string;
    started_on: string | null; completed_on: string | null; hours_milli: number | null;
    official_credit_milli: number | null; official_credit_unit: string | null;
    claimed_credit_milli: number | null; claimed_credit_unit: string | null;
    category_id: number | null; related_certification_id: string | null;
    instructor: string | null; location: string | null; delivery_mode: string | null;
    reference: string | null; url: string | null; notes: string | null;
    evidence_required: boolean | null; archived: boolean;
  };
  type Category = { id: number; name: string };
  type Certification = { id: string; title: string; archived: boolean };
  let { workspaceId, onDraft }: { workspaceId: string; onDraft: (open:boolean)=>void } = $props();
  const kinds = ['course','training','conference','learning_path','lab','exam','workshop','webinar','publication','teaching','self_study','work_experience','custom'];
  const label = (value: string) => value.replaceAll('_', ' ');
  const nullable = (value: string) => value.trim() || null;
  function fromRecord(item: Activity | null) {
    return {
      id: item?.id ?? '', title: item?.title ?? '', provider: item?.provider ?? '', kind: item?.kind ?? 'course', status: item?.status ?? 'unknown',
      started: item?.started_on ?? '', completed: item?.completed_on ?? '', hours: unitsText(item?.hours_milli ?? null, 3),
      official: unitsText(item?.official_credit_milli ?? null, 3), officialUnit: item?.official_credit_unit ?? '',
      claimed: unitsText(item?.claimed_credit_milli ?? null, 3), claimedUnit: item?.claimed_credit_unit ?? '',
      category: item?.category_id?.toString() ?? '', related: item?.related_certification_id ?? '', instructor: item?.instructor ?? '',
      location: item?.location ?? '', delivery: item?.delivery_mode ?? '', reference: item?.reference ?? '', url: item?.url ?? '', notes: item?.notes ?? '',
      evidence: item?.evidence_required == null ? '' : String(item.evidence_required), archived: item?.archived ?? false,
    };
  }
  type Draft = ReturnType<typeof fromRecord>;
  function toRecord(d: Draft): Activity {
    const official = creditPair(d.official, d.officialUnit);
    const claimed = creditPair(d.claimed, d.claimedUnit);
    return { id: d.id, title: d.title.trim(), provider: nullable(d.provider), kind: d.kind, status: d.status,
      started_on: nullable(d.started), completed_on: d.status === 'planned' ? null : nullable(d.completed), hours_milli: decimalUnits(d.hours, 3),
      official_credit_milli: official.amount, official_credit_unit: official.unit, claimed_credit_milli: claimed.amount, claimed_credit_unit: claimed.unit,
      category_id: d.category ? Number(d.category) : null, related_certification_id: nullable(d.related), instructor: nullable(d.instructor), location: nullable(d.location),
      delivery_mode: nullable(d.delivery), reference: nullable(d.reference), url: nullable(d.url), notes: nullable(d.notes), evidence_required: d.evidence === '' ? null : d.evidence === 'true', archived: d.archived };
  }
  let records = $state<Activity[]>([]);
  let categories = $state<Category[]>([]);
  let certifications = $state<Certification[]>([]);
  let templates = $state<Template[]>([]);
  let query = $state('');
  let filter = $state('active');
  let providerFilter = $state('');
  let categoryFilter = $state('');
  let dateFrom = $state('');
  let dateTo = $state('');
  let sortOrder = $state('date_desc');
  let kindFilter = $state('all');
  let statusFilter = $state('all');
  let draft = $state<Draft | null>(null);
  $effect(() => { onDraft(draft !== null); });
  let selected = $state<Activity | null>(null);
  let templateKey = $state('');
  let categoryHint = $state('');
  let error = $state('');
  let catalogueError = $state('');
  let message = $state('');
  let busy = $state(false);
  let loaded = $state(false);
  let confirming = $state(false);
  let recordHeading = $state<HTMLHeadingElement>();
  function focusRecordHeading() {
    void tick().then(() => { if (recordHeading?.isConnected) recordHeading.focus(); });
  }
  let visible = $derived(browseRecords(records, 'activity', { query, archive: filter, type: kindFilter, provider: providerFilter, category: categoryFilter, from: dateFrom, to: dateTo, sort: sortOrder, status: statusFilter }));
  let providers = $derived(providerOptions(records));
  let duplicates = $derived(draft ? possibleDuplicates(records, 'activity', { id: draft.id, title: draft.title, provider: draft.provider, kind: draft.kind, archived: draft.archived, category_id: null, started_on: draft.started || null, completed_on: draft.status === 'planned' ? null : draft.completed || null }) : []);
  async function run(action: () => Promise<void>) {
    if (busy) return;
    busy = true; error = ''; message = '';
    try { await action(); } catch (e) { error = String(e); } finally { busy = false; }
  }
  async function refresh() {
    records = await invoke<Activity[]>('activity_list', { workspaceId });
    categories = await invoke<Category[]>('certification_categories', { workspaceId });
    certifications = await invoke<Certification[]>('certification_list', { workspaceId });
    loaded = true; catalogueError = '';
    try { templates = await invoke<Template[]>('activity_templates'); } catch (e) { templates = []; catalogueError = String(e); }
  }
  function add() { selected = null; draft = fromRecord(null); templateKey = ''; categoryHint = ''; confirming = false; error = ''; message = ''; focusRecordHeading(); }
  function back() { draft = null; selected = null; confirming = false; error = ''; message = ''; focusRecordHeading(); }
  function edit() { if (selected) { draft = fromRecord(selected); templateKey = ''; categoryHint = ''; confirming = false; error = ''; focusRecordHeading(); } }
  function chooseTemplate(key: string) {
    if (!draft || draft.id) return;
    templateKey = key; categoryHint = '';
    const template = templates.find(item => item.id === key);
    if (!template) return;
    const defaults = activityDefaults(template);
    draft.title = defaults.title; draft.provider = defaults.provider; draft.kind = defaults.kind;
    draft.hours = defaults.hours; draft.official = defaults.official; draft.officialUnit = defaults.officialUnit;
    const category = categories.find(item => item.name.toLowerCase() === defaults.categoryName.toLowerCase());
    draft.category = category?.id.toString() ?? '';
    categoryHint = category ? '' : defaults.categoryName;
  }
  function useHours() {
    if (!draft) return;
    error = '';
    try {
      const suggestion = creditsFromHours(draft.hours, draft.official, draft.claimed, draft.claimedUnit);
      draft.claimed = suggestion.claimed;
      draft.claimedUnit = suggestion.claimedUnit;
    } catch (e) { error = String(e); }
  }
  async function save() {
    await run(async () => {
      if (!draft || pickingFiles) return;
      const record = toRecord(draft);
      if (record.id) { await invoke('activity_update', { workspaceId, record }); selected = record; }
      else { selected = await invoke<Activity>('activity_create', { workspaceId, record, draftToken, draftTypes }); }
      draft = null; confirming = false; message = 'Activity saved.'; focusRecordHeading(); await refresh();
    });
  }
  async function remove() {
    if (!selected || !confirming) return;
    const id = selected.id;
    await run(async () => { await invoke('activity_delete', { workspaceId, id }); selected = null; confirming = false; message = 'Activity deleted.'; focusRecordHeading(); await refresh(); });
  }
  const quantity = (amount: number | null, unit: string | null) => amount == null ? null : `${unitsText(amount, 3)} ${unit ?? ''}`.trim();
  onMount(() => { void run(refresh); });
</script>

<section class="certifications-page">
  {#if draft}
    {#if !draft.id}<p class="muted">After saving, use Attachments &amp; evidence in the activity details to add certificates, badges or other proof.</p>{/if}
    <div class="record-heading"><h2 bind:this={recordHeading} tabindex="-1">{draft.id ? 'Edit activity' : 'Add activity'}</h2><button disabled={busy} onclick={() => { draft = null; error = ''; focusRecordHeading(); }}><ArrowLeft size={16} />Cancel</button></div>
    {#if !draft.id}
      <label for="activity-template">Start with a template (optional)</label>
      <select id="activity-template" value={templateKey} disabled={busy} onchange={(event) => chooseTemplate(event.currentTarget.value)}><option value="">Enter manually</option>{#each templates as item (item.id)}<option value={item.id}>{item.title} · r{item.revision}</option>{/each}</select>
      {#if templateKey}<p class="muted">Prefilled values are suggestions. Confirm actual duration and credits. No claims are submitted automatically.</p>{/if}
      {#if catalogueError}<p role="alert">Templates unavailable: {catalogueError}</p>{/if}
    {/if}
    <form onsubmit={(event) => { event.preventDefault(); void save(); }}>
      <fieldset disabled={busy || pickingFiles}>
        <div class="record-grid">
          <label>Name<input required maxlength="120" bind:value={draft.title} /></label>
          <label>Provider<input maxlength="120" list="activity-providers" bind:value={draft.provider} /></label>
          <datalist id="activity-providers">{#each providers as provider}<option value={provider}></option>{/each}</datalist>
          <label>Type<select bind:value={draft.kind}>{#each kinds as kind}<option value={kind}>{label(kind)}</option>{/each}</select></label>
          <label>Status<select bind:value={draft.status} onchange={() => { if (draft?.status === 'planned') draft.completed = ''; }}><option value="completed">Completed</option><option value="planned">Planned</option><option value="unknown">Unknown</option></select></label>
          <label>Start date<input type="date" min="0001-01-01" max="9999-12-31" bind:value={draft.started} /></label>
          {#if draft.status !== 'planned'}<label>Completion date<input type="date" min={draft.started || '0001-01-01'} max="9999-12-31" bind:value={draft.completed} /></label>{/if}
          <label>Duration (hours)<input inputmode="decimal" placeholder="Unknown" bind:value={draft.hours} /></label>
          <label>Category<select bind:value={draft.category}><option value="">None</option>{#each categories as category (category.id)}<option value={String(category.id)}>{category.name}</option>{/each}</select></label>
        </div>
        {#if categoryHint}<p class="muted">Template suggests category {categoryHint}. Create it in Settings → Categories if needed.</p>{/if}
        <details class="record-more" open={!!draft.official || !!draft.claimed}><summary>Continuing education credits</summary>
          <div class="record-grid">
            <label>Official credits<input inputmode="decimal" bind:value={draft.official} placeholder="Unknown" /></label>
            <label>Official unit<input maxlength="120" bind:value={draft.officialUnit} placeholder="CPE / CEU / ECE" /></label>
            <label>Claimed credits<input inputmode="decimal" bind:value={draft.claimed} placeholder="Unknown" /></label>
            <label>Claimed unit<input maxlength="120" bind:value={draft.claimedUnit} placeholder="CPE / CEU / ECE" /></label>
          </div>
          <div class="actions"><button type="button" disabled={busy || !draft.hours.trim() || !!draft.official.trim() || !!draft.claimed.trim() || !draft.claimedUnit.trim()} onclick={useHours}>Use hours as claimed credits (1:1)</button></div>
          <p class="muted">Enter the claimed unit first. Use the 1:1 conversion only if the issuer allows it. This fills your own declaration, not official or accepted credits. Duration and credits are independent. Blank means unknown; zero is an explicit value.</p>
        </details>
        <details class="record-more"><summary>Additional information</summary>
          <div class="record-grid">
            <label>Related certification<select bind:value={draft.related}><option value="">None</option>{#each certifications as cert (cert.id)}<option value={cert.id}>{cert.title}{cert.archived ? ' (archived)' : ''}</option>{/each}</select></label>
            <label>Instructor<input maxlength="512" bind:value={draft.instructor} /></label>
            <label>Location<input maxlength="512" bind:value={draft.location} /></label>
            <label>Delivery mode<input maxlength="120" bind:value={draft.delivery} placeholder="Online / classroom / hybrid" /></label>
            <label>Reference / course code<input maxlength="512" bind:value={draft.reference} /></label>
            <label>URL<input type="url" maxlength="2048" bind:value={draft.url} /></label>
            <label>Evidence required<select bind:value={draft.evidence}><option value="">Unknown</option><option value="true">Yes</option><option value="false">No</option></select></label>
          </div>
          <label>Notes<textarea rows="3" maxlength="20000" bind:value={draft.notes}></textarea></label>
          {#if draft.id}<label class="record-check"><input type="checkbox" bind:checked={draft.archived} />Archive activity</label>{/if}
        </details>
        {#if duplicates.length}
          <div class="notice" role="status"><strong>Possible duplicate</strong><p>Review the matching records before saving. Separate records are allowed.</p><ul>{#each duplicates.slice(0, 5) as match}<li>{match.title}{match.archived ? ' (archived)' : ''} · {match.provider ?? 'Unknown provider'} · {match.completed_on ?? match.started_on ?? 'No date'}</li>{/each}</ul>{#if duplicates.length > 5}<p>And {duplicates.length - 5} more.</p>{/if}</div>
        {/if}
        <div class="actions"><button class="primary" type="submit">Save activity</button></div>
      {#if !draft.id}<DraftEvidence {workspaceId} kind="activity" bind:token={draftToken} bind:types={draftTypes} bind:picking={pickingFiles} />{/if}
      </fieldset>
    </form>
  {:else if selected}
    <div class="record-heading"><h2 bind:this={recordHeading} tabindex="-1">{selected.title}</h2><button disabled={busy} onclick={back}><ArrowLeft size={16} />Back</button></div>
    <dl class="record-details">
      {#each [['Provider', selected.provider], ['Type', label(selected.kind)], ['Status', label(selected.status)], ['Start date', selected.started_on], ['Completion date', selected.completed_on], ['Duration', quantity(selected.hours_milli, 'hours')], ['Official credits', quantity(selected.official_credit_milli, selected.official_credit_unit)], ['Claimed credits', quantity(selected.claimed_credit_milli, selected.claimed_credit_unit)], ['Category', categories.find(c => c.id === selected?.category_id)?.name], ['Related certification', certifications.find(c => c.id === selected?.related_certification_id)?.title], ['Instructor', selected.instructor], ['Location', selected.location], ['Delivery mode', selected.delivery_mode], ['Reference', selected.reference], ['URL', selected.url], ['Evidence required', selected.evidence_required == null ? null : selected.evidence_required ? 'Yes' : 'No'], ['Archived', selected.archived ? 'Yes' : null], ['Notes', selected.notes]] as [name,value]}
        {#if value != null && value !== ''}<dt>{name}</dt><dd class="record-notes">{value}</dd>{/if}
      {/each}
    </dl>
    {#key selected.id}<Evidence {workspaceId} kind="activity" ownerId={selected.id} />{/key}
    <div class="actions"><button class="primary" disabled={busy} onclick={edit}>Edit</button><button disabled={busy} onclick={() => { confirming = true; }}>Delete</button></div>
    {#if confirming}<div class="notice"><p>Delete this activity permanently? Linked records may prevent deletion.</p><div class="actions"><button disabled={busy} onclick={() => { confirming = false; }}>Cancel</button><button disabled={busy} onclick={remove}>Confirm delete</button></div></div>{/if}
  {:else}
    <div class="record-heading"><h2 bind:this={recordHeading} tabindex="-1">Activities</h2><button class="primary" disabled={busy || !loaded} onclick={add}><Plus size={16} />Add activity</button></div>
    <div class="record-toolbar"><label class="record-search"><Search size={18} /><input aria-label="Search activities" placeholder="Search activities" bind:value={query} /></label><select aria-label="Archive filter" bind:value={filter}><option value="active">Active</option><option value="archived">Archived</option><option value="all">All</option></select><select aria-label="Activity type filter" bind:value={kindFilter}><option value="all">All types</option>{#each kinds as kind}<option value={kind}>{label(kind)}</option>{/each}</select><select aria-label="Activity status filter" bind:value={statusFilter}><option value="all">All statuses</option><option value="completed">Completed</option><option value="planned">Planned</option><option value="unknown">Unknown</option></select></div>
    <details class="record-more record-filters"><summary>More filters &amp; sorting</summary>
      <div class="record-grid">
        <label>Provider<select bind:value={providerFilter}><option value="">All providers</option><option value="missing">Unknown provider</option>{#each providers as provider}<option value={'provider:'+provider}>{provider}</option>{/each}</select></label>
        <label>Category<select bind:value={categoryFilter}><option value="">All categories</option><option value="__none__">No category</option>{#each categories as category (category.id)}<option value={String(category.id)}>{category.name}</option>{/each}</select></label>
        <label>Completion / start date from<input type="date" bind:value={dateFrom}/></label>
        <label>Completion / start date to<input type="date" min={dateFrom || '0001-01-01'} bind:value={dateTo}/></label>
        <label>Sort by<select bind:value={sortOrder}><option value="date_desc">Date: newest first</option><option value="date_asc">Date: oldest first</option><option value="name_asc">Name: A–Z</option><option value="name_desc">Name: Z–A</option></select></label>
      </div>
      <div class="actions"><button onclick={()=>{providerFilter='';categoryFilter='';dateFrom='';dateTo='';sortOrder='date_desc';}}>Reset additional filters</button></div>
      {#if dateFrom && dateTo && dateFrom > dateTo}<p role="alert">The end date must not precede the start date.</p>{/if}
      <p class="muted">Date ranges exclude undated records. Unknown dates sort last.</p>
    </details>
    {#if loaded}<p class="muted" role="status">{visible.length} of {records.length} records</p>{/if}
    {#each visible as item (item.id)}<button class="record-list-item" disabled={busy} onclick={() => { selected = item; confirming = false; message = ''; error = ''; focusRecordHeading(); }}><BookOpen size={22} /><span><strong>{item.title}</strong><small class="muted">{item.provider ?? 'Unknown provider'} · {label(item.kind)} · {item.status}</small></span><span class="record-expiry">{item.completed_on ?? item.started_on ?? 'No date'}</span></button>{/each}
    {#if loaded && visible.length === 0}<p class="muted record-empty">No matching activities.</p>{/if}
    {#if !loaded && !busy}<button onclick={() => run(refresh)}>Retry</button>{/if}
  {/if}
  {#if busy}<p role="status" class="muted">Working…</p>{/if}
  {#if error}<p role="alert">{error}</p>{/if}
  {#if message}<p role="status">{message}</p>{/if}
</section>
