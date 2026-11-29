<script lang="ts">
  import DraftEvidence from './DraftEvidence.svelte';
  let draftTypes = $state<string[]>([]);
  let draftToken = $state<string|null>(null);
  let pickingFiles = $state(false);
  import { browseRecords, possibleDuplicates, providerOptions } from './lib/record-browser.js';
  import { onMount, tick } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { Plus, Search, Award, ArrowLeft } from '@lucide/svelte';
  import TemplateDetails from './TemplateDetails.svelte';
  import RenewalHistory from './RenewalHistory.svelte';
  import CredentialAward from './CredentialAward.svelte';
  import Evidence from './Evidence.svelte';
  import Payments from './Payments.svelte';
  import type { Template } from './lib/template-types';
  import { credentialExpirySuggestion } from './lib/issuer-guidance.js';

  type Certification = {
    id: string; title: string; provider: string | null; kind: string;
    issued_on: string | null; expires_on: string | null; credential_id: string | null;
    certificate_number: string | null; category_id: number | null; url: string | null;
    notes: string | null; archived: boolean;
  };
  type Draft = { id: string; title: string; provider: string; kind: string; issued_on: string; expires_on: string; credential_id: string; certificate_number: string; category: string; url: string; notes: string; archived: boolean };
  type TemplateSummary = { id: string; revision: number; title: string; provider: string | null };
  type Category = { id: number; name: string };
  let { workspaceId, onDraft }: { workspaceId: string; onDraft: (open:boolean)=>void } = $props();
  const kinds = [ ['renewable', 'Renewable'], ['fixed_expiry', 'Fixed expiry'], ['lifetime', 'Does not expire'], ['unknown', 'Unknown validity'] ];
  let records = $state<Certification[]>([]);
  let templates = $state<TemplateSummary[]>([]);
  let categories = $state<Category[]>([]);
  let query = $state('');
  let filter = $state('active');
  let providerFilter = $state('');
  let categoryFilter = $state('');
  let dateFrom = $state('');
  let dateTo = $state('');
  let sortOrder = $state('date_desc');
  let kindFilter = $state('all');
  let selected = $state<Certification | null>(null);
  let snapshot = $state<Template | null>(null);
  let draft = $state<Draft | null>(null);
  $effect(() => { onDraft(draft !== null); });
  let chosenTemplate = $state<Template | null>(null);
  let templateKey = $state('');
  let confirming = $state(false);
  let recordHeading = $state<HTMLHeadingElement>();
  function focusRecordHeading() {
    void tick().then(() => { if (recordHeading?.isConnected) recordHeading.focus(); });
  }
  let busy = $state(false);
  let loaded = $state(false);
  let error = $state('');
  let catalogueError = $state('');
  let message = $state('');
  let visible = $derived(browseRecords(records, 'certification', { query, archive: filter, type: kindFilter, provider: providerFilter, category: categoryFilter, from: dateFrom, to: dateTo, sort: sortOrder }));
  let providers = $derived(providerOptions(records));
  let duplicates = $derived(draft ? possibleDuplicates(records, 'certification', { id: draft.id, title: draft.title, provider: draft.provider, kind: draft.kind, archived: draft.archived, category_id: null, issued_on: draft.issued_on || null, credential_id: draft.credential_id, certificate_number: draft.certificate_number }) : []);
  let proposedExpiry = $derived(draft && draft.kind !== 'lifetime' ? credentialExpirySuggestion(chosenTemplate, draft.issued_on) : null);

  function kindLabel(value: string) { return kinds.find(item => item[0] === value)?.[1] ?? value; }
  function nullable(value: string) { return value.trim() || null; }
  function fromRecord(item: Certification | null): Draft {
    return { id: item?.id ?? '', title: item?.title ?? '', provider: item?.provider ?? '', kind: item?.kind ?? 'unknown', issued_on: item?.issued_on ?? '', expires_on: item?.expires_on ?? '', credential_id: item?.credential_id ?? '', certificate_number: item?.certificate_number ?? '', category: item?.category_id?.toString() ?? '', url: item?.url ?? '', notes: item?.notes ?? '', archived: item?.archived ?? false };
  }
  function toRecord(value: Draft): Certification {
    return { id: value.id, title: value.title.trim(), provider: nullable(value.provider), kind: value.kind, issued_on: nullable(value.issued_on), expires_on: value.kind === 'lifetime' ? null : nullable(value.expires_on), credential_id: nullable(value.credential_id), certificate_number: nullable(value.certificate_number), category_id: value.category ? Number(value.category) : null, url: nullable(value.url), notes: nullable(value.notes), archived: value.archived };
  }
  async function run(action: () => Promise<void>) {
    if (busy) return;
    busy = true; error = ''; message = '';
    try { await action(); } catch (e) { error = String(e); } finally { busy = false; }
  }
  async function refresh() {
    const result = await invoke<Certification[]>('certification_list', { workspaceId });
    records = result;
    loaded = true;
    categories = await invoke<Category[]>('certification_categories', { workspaceId });
    catalogueError = '';
    try { templates = await invoke<TemplateSummary[]>('certification_templates'); }
    catch (e) { templates = []; catalogueError = `Templates unavailable: ${String(e)}`; }
  }
  function add() {
    selected = null; snapshot = null; draft = fromRecord(null); chosenTemplate = null; templateKey = ''; confirming = false; error = ''; message = ''; focusRecordHeading();
  }
  function back() {
    draft = null; selected = null; snapshot = null; chosenTemplate = null; confirming = false; error = ''; message = ''; focusRecordHeading();
  }
  async function inspect(item: Certification) {
    await run(async () => {
      const saved = await invoke<Template | null>('certification_snapshot', { workspaceId, id: item.id });
      selected = item; snapshot = saved; confirming = false; focusRecordHeading();
    });
  }
  function edit() {
    if (!selected) return;
    draft = fromRecord(selected); chosenTemplate = snapshot; confirming = false; error = ''; message = ''; focusRecordHeading();
  }
  async function chooseTemplate(key: string) {
    await run(async () => {
      if (!draft || draft.id) return;
      if (!key) { chosenTemplate = null; templateKey = ''; return; }
      const entry = templates.find(item => item.id === key);
      if (!entry) throw new Error('Template is no longer available.');
      const template = await invoke<Template>('template_get', { id: entry.id, revision: entry.revision });
      if (template.data.type !== 'certification') throw new Error('Not a certification template.');
      chosenTemplate = template; templateKey = key;
      draft.title = template.title; draft.provider = template.provider ?? ''; draft.kind = template.data.kind;
      if (draft.kind === 'lifetime') draft.expires_on = '';
    });
  }
  async function save() {
    if (!draft) return;
    await run(async () => {
      if (!draft || pickingFiles) return;
      const record = toRecord(draft);
      if (record.issued_on && record.expires_on && record.expires_on < record.issued_on) throw new Error('Expiry must not precede issue date.');
      if (record.id) {
        await invoke('certification_update', { workspaceId, record });
        selected = record;
      } else {
        const template = chosenTemplate ? { id: chosenTemplate.id, revision: chosenTemplate.revision } : null;
        selected = await invoke<Certification>('certification_create', { workspaceId, record, template, draftToken, draftTypes });
        snapshot = chosenTemplate;
      }
      draft = null; chosenTemplate = null; confirming = false;
      message = 'Certification saved.'; focusRecordHeading();
      await refresh();
    });
  }
  async function remove() {
    if (!selected || !confirming) return;
    const id = selected.id;
    await run(async () => {
      await invoke('certification_delete', { workspaceId, id });
      selected = null; snapshot = null; confirming = false;
      message = 'Certification deleted.'; focusRecordHeading();
      await refresh();
    });
  }
  onMount(() => { void run(refresh); });
</script>

<section class="certifications-page">
  {#if draft}
    {#if !draft.id}<p class="muted">After saving, use Attachments &amp; evidence in the certification details to add certificates, badges or other proof.</p>{/if}
    <div class="record-heading"><h2 bind:this={recordHeading} tabindex="-1">{draft.id ? 'Edit certification' : 'Add certification'}</h2><button disabled={busy} onclick={() => { draft = null; chosenTemplate = null; error = ''; focusRecordHeading(); }}><ArrowLeft size={16} />Cancel</button></div>
    {#if !draft.id}
      <label for="cert-template">Start with a template (optional)</label>
      <select id="cert-template" value={templateKey} disabled={busy} onchange={(event) => { void chooseTemplate(event.currentTarget.value); }}>
        <option value="">Enter manually</option>
        {#each templates as item (item.id)}<option value={item.id}>{item.title} — {item.provider ?? 'Unknown provider'} · r{item.revision}</option>{/each}
      </select>
      {#if templates.length === 0}<p class="muted">Install certification templates in Settings → Template Manager, or enter details manually.</p>{/if}
      {#if catalogueError}<p role="alert">{catalogueError}</p>{/if}
    {/if}
    <form onsubmit={(event) => { event.preventDefault(); void save(); }}>
      <fieldset disabled={busy || pickingFiles}>
        <div class="record-grid">
          <label>Name<input required maxlength="120" bind:value={draft.title} placeholder="Certification name" /></label>
          <label>Provider<input maxlength="120" list="certification-providers" bind:value={draft.provider} placeholder="Optional" /></label>
          <datalist id="certification-providers">{#each providers as provider}<option value={provider}></option>{/each}</datalist>
          <label>Validity type<select bind:value={draft.kind} disabled={chosenTemplate !== null} onchange={() => { if (draft?.kind === 'lifetime') draft.expires_on = ''; }}>{#each kinds as [value,label]}<option {value}>{label}</option>{/each}</select></label>
          <label>Issue date<input type="date" min="0001-01-01" max="9999-12-31" bind:value={draft.issued_on} /></label>
          {#if draft.kind !== 'lifetime'}<label>Expiration date<input type="date" min={draft.issued_on || '0001-01-01'} max="9999-12-31" bind:value={draft.expires_on} /></label>{/if}
        </div>
        {#if proposedExpiry && !draft.id}
          <div class="record-hint"><span>Suggested expiry: {proposedExpiry}. Confirm against your actual certificate.</span><button type="button" onclick={() => { if (draft && proposedExpiry) draft.expires_on = proposedExpiry; }}>Use date</button></div>
        {/if}
        {#if chosenTemplate}
          <details class="record-more"><summary>Selected template · {chosenTemplate.title} (r{chosenTemplate.revision})</summary><TemplateDetails template={chosenTemplate} /><p class="muted">Requirements are stored as a snapshot, not a confirmation of eligibility or renewal.</p></details>
        {/if}
        <details class="record-more">
          <summary>Additional information</summary>
          <div class="record-grid">
            <label>Credential ID<input maxlength="512" bind:value={draft.credential_id} /></label>
            <label>Certificate number<input maxlength="512" bind:value={draft.certificate_number} /></label>
            <label>Category<select bind:value={draft.category}><option value="">None</option>{#each categories as category (category.id)}<option value={String(category.id)}>{category.name}</option>{/each}</select></label>
            <label>Verification URL<input type="url" maxlength="2048" bind:value={draft.url} /></label>
          </div>
          <label>Notes<textarea rows="3" maxlength="20000" bind:value={draft.notes}></textarea></label>
          {#if draft.id}<label class="record-check"><input type="checkbox" bind:checked={draft.archived} />Archive certification</label>{/if}
        </details>
        {#if duplicates.length}
          <div class="notice" role="status"><strong>Possible duplicate</strong><p>Review the matching records before saving. Separate records are allowed.</p><ul>{#each duplicates.slice(0, 5) as match}<li>{match.title}{match.archived ? ' (archived)' : ''} · {match.provider ?? 'Unknown provider'} · {match.issued_on ?? 'No issue date'}</li>{/each}</ul>{#if duplicates.length > 5}<p>And {duplicates.length - 5} more.</p>{/if}</div>
        {/if}
        <div class="actions"><button class="primary" type="submit" disabled={busy || !draft.title.trim()}>Save certification</button></div>
      {#if !draft.id}<DraftEvidence {workspaceId} kind="certification" bind:token={draftToken} bind:types={draftTypes} bind:picking={pickingFiles} />{/if}
      </fieldset>
    </form>
  {:else if selected}
    <div class="record-heading"><h2 bind:this={recordHeading} tabindex="-1">{selected.title}</h2><button disabled={busy} onclick={back}><ArrowLeft size={16} />Back</button></div>
    <p class="muted">{selected.provider ?? 'Unknown provider'} · {kindLabel(selected.kind)}{selected.archived ? ' · Archived' : ''}</p>
    <dl class="record-details">
      <dt>Issued</dt><dd>{selected.issued_on ?? 'Unknown'}</dd>
      <dt>Expires</dt><dd>{selected.kind === 'lifetime' ? 'Does not expire' : selected.expires_on ?? 'Unknown'}</dd>
      {#if selected.credential_id}<dt>Credential ID</dt><dd>{selected.credential_id}</dd>{/if}
      {#if selected.certificate_number}<dt>Certificate number</dt><dd>{selected.certificate_number}</dd>{/if}
      {#if selected.category_id !== null}<dt>Category</dt><dd>{categories.find(item => item.id === selected?.category_id)?.name ?? 'Unknown'}</dd>{/if}
      {#if selected.url}<dt>Verification URL</dt><dd>{selected.url}</dd>{/if}
      {#if selected.notes}<dt>Notes</dt><dd class="record-notes">{selected.notes}</dd>{/if}
    </dl>
    {#key selected.id}<Evidence {workspaceId} kind="certification" ownerId={selected.id} /><Payments {workspaceId} certificationId={selected.id} />{/key}
    {#if snapshot}<details class="record-more"><summary>Saved template requirements · r{snapshot.revision}</summary><TemplateDetails template={snapshot} /></details>{/if}
    {#key selected.id}<CredentialAward {workspaceId} certificationId={selected.id} issuedOn={selected.issued_on} archived={selected.archived} />{/key}
    {#if selected.kind === 'renewable'}
      {#key selected.id}
        <RenewalHistory {workspaceId} certificationId={selected.id} issuedOn={selected.issued_on} expiresOn={selected.expires_on} archived={selected.archived} savedTemplate={snapshot} {templates} onRenewed={(id, expiry) => {
          if (selected?.id === id) selected = { ...selected, expires_on: expiry };
          records = records.map(item => item.id === id ? { ...item, expires_on: expiry } : item);
        }} />
      {/key}
    {/if}
    <div class="actions"><button class="primary" disabled={busy} onclick={edit}>Edit</button><button disabled={busy} onclick={() => { confirming = !confirming; }}>Delete</button></div>
    {#if confirming}<div class="record-hint"><span>Permanently delete this certification? Records with dependent history cannot be deleted.</span><button disabled={busy} onclick={remove}>Confirm deletion</button><button disabled={busy} onclick={() => { confirming = false; }}>Cancel</button></div>{/if}
  {:else}
    <div class="record-heading"><h2 bind:this={recordHeading} tabindex="-1">My certifications</h2><button class="primary" disabled={busy || !loaded} onclick={add}><Plus size={17} />Add certification</button></div>
    <div class="record-toolbar"><label class="record-search"><Search size={17} /><input aria-label="Search certifications" placeholder="Search certifications…" bind:value={query} /></label><select aria-label="Filter certifications" bind:value={filter}><option value="active">Not archived</option><option value="archived">Archived</option><option value="all">All records</option></select></div>
    <details class="record-more record-filters"><summary>More filters &amp; sorting</summary>
      <div class="record-grid">
        <label>Validity<select bind:value={kindFilter}><option value="all">All types</option>{#each kinds as [value,label]}<option {value}>{label}</option>{/each}</select></label>
        <label>Provider<select bind:value={providerFilter}><option value="">All providers</option><option value="missing">Unknown provider</option>{#each providers as provider}<option value={'provider:'+provider}>{provider}</option>{/each}</select></label>
        <label>Category<select bind:value={categoryFilter}><option value="">All categories</option><option value="__none__">No category</option>{#each categories as category (category.id)}<option value={String(category.id)}>{category.name}</option>{/each}</select></label>
        <label>Expiration date from<input type="date" bind:value={dateFrom}/></label>
        <label>Expiration date to<input type="date" min={dateFrom || '0001-01-01'} bind:value={dateTo}/></label>
        <label>Sort by<select bind:value={sortOrder}><option value="date_desc">Date: newest first</option><option value="date_asc">Date: oldest first</option><option value="name_asc">Name: A–Z</option><option value="name_desc">Name: Z–A</option></select></label>
      </div>
      <div class="actions"><button onclick={()=>{providerFilter='';categoryFilter='';dateFrom='';dateTo='';sortOrder='date_desc';kindFilter='all';}}>Reset additional filters</button></div>
      {#if dateFrom && dateTo && dateFrom > dateTo}<p role="alert">The end date must not precede the start date.</p>{/if}
      <p class="muted">Date ranges exclude undated records. Unknown dates sort last.</p>
    </details>
    {#if loaded}<p class="muted" role="status">{visible.length} of {records.length} records</p>{/if}
    {#each visible as item (item.id)}
      <button class="record-list-item" disabled={busy} onclick={() => inspect(item)}><Award size={22} /><span><strong>{item.title}</strong><small>{item.provider ?? 'Unknown provider'} · {kindLabel(item.kind)}</small></span><span class="record-expiry">{item.kind === 'lifetime' ? 'Lifetime' : item.expires_on ?? 'No expiry recorded'}</span></button>
    {:else}
      <p class="muted record-empty">{!loaded ? 'Loading certifications…' : records.length ? 'No matching certifications.' : 'No certifications yet. Add your first certification to get started.'}</p>
    {/each}
    <div class="actions"><button disabled={busy} onclick={() => run(refresh)}>Refresh</button></div>
  {/if}
  {#if busy}<p role="status" class="muted">Working…</p>{/if}
  {#if error}<p role="alert">{error}</p>{/if}
  {#if message}<p role="status">{message}</p>{/if}
</section>
