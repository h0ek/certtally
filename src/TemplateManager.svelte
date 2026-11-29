<script lang="ts">
  import { onMount } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import TemplateDetails from './TemplateDetails.svelte';
  import TemplateEditor from './TemplateEditor.svelte';
  import type { Entry, OnlineEntry, Template, TemplatePack } from './lib/template-types';
  let entries = $state<Entry[]>([]);
  let search = $state('');
  let selected = $state<Template | null>(null);
  let revisions = $state<number[]>([]);
  let pack = $state<TemplatePack | null>(null);
  let previewIndex = $state(0);
  let previewOrigin = $state<'local' | 'bundled' | 'online'>('local');
  let onlineEntries = $state<OnlineEntry[] | null>(null);
  let onlineSearch = $state('');
  let onlineVisible = $derived((onlineEntries ?? []).filter(entry =>
    [entry.id, entry.title, entry.provider ?? '', entry.kind].some(value => value.toLowerCase().includes(onlineSearch.trim().toLowerCase()))));
  let busy = $state(false);
  let error = $state('');
  let message = $state('');
  let editor = $state<{ initial: Template | null; mode: 'new' | 'fork' | 'revise' } | null>(null);
  let visible = $derived(entries.filter(([id]) => id.includes(search.trim().toLowerCase())));
  let preview = $derived(pack?.templates[previewIndex]);

  async function run(action: () => Promise<void>) {
    if (busy) return;
    busy = true;
    error = '';
    message = '';
    try { await action(); } catch (e) { error = String(e); } finally { busy = false; }
  }
  async function refresh() {
    entries = await invoke<Entry[]>('template_list');
  }
  async function pick() {
    await run(async () => {
      const result = await invoke<TemplatePack | null>('template_pick');
      if (result) { pack = result; previewIndex = 0; previewOrigin = 'local'; }
    });
  }
  async function loadBundled() {
    await run(async () => {
      pack = await invoke<TemplatePack>('bundled_template_pack');
      previewIndex = 0;
      previewOrigin = 'bundled';
    });
  }
  async function loadOnline() {
    await run(async () => {
      onlineEntries = null;
      onlineEntries = await invoke<OnlineEntry[]>('online_template_list');
    });
  }
  async function previewOnline(entry: OnlineEntry) {
    await run(async () => {
      pack = await invoke<TemplatePack>('online_template_preview', { entry });
      previewIndex = 0;
      previewOrigin = 'online';
    });
  }
  function localStatus(entry: OnlineEntry) {
    const local = entries.find(([id]) => id === entry.id);
    if (!local) return 'Not installed';
    if (local[1] < entry.revision) return `Update available · local r${local[1]}`;
    if (local[1] > entry.revision) return `Older revision · local r${local[1]}`;
    return 'Installed revision';
  }
  async function install(single = false) {
    if (!pack || (single && !preview)) return;
    const candidate = single && preview ? { schema_version: pack.schema_version, templates: [preview] } : pack;
    await run(async () => {
      const result = await invoke<{ added: number; unchanged: number }>('template_import', { json: JSON.stringify(candidate) });
      pack = null;
      if (selected) revisions = await invoke<number[]>('template_revisions', { id: selected.id });
      message = `Imported ${result.added} revision(s); ${result.unchanged} already installed.`;
      await refresh();
    });
  }
  async function inspect(entry: Entry) {
    await run(async () => {
      const template = await invoke<Template>('template_get', { id: entry[0], revision: entry[1] });
      const available = await invoke<number[]>('template_revisions', { id: entry[0] });
      selected = template;
      revisions = available;
    });
  }
  async function exportEntries(selection: Entry[]) {
    await run(async () => {
      if (await invoke<boolean>('template_export', { selection })) message = 'Template export saved.';
    });
  }
  async function save(template: Template) {
    await run(async () => {
      await invoke('template_import', { json: JSON.stringify({ schema_version: 2, templates: [template] }) });
      editor = null;
      selected = template;
      revisions = await invoke<number[]>('template_revisions', { id: template.id });
      message = 'Custom template saved.';
      await refresh();
    });
  }
  onMount(() => { void run(refresh); });
</script>
<section>
  <h2>Template Manager</h2>
  <p class="muted">Shared by all workspaces. Local imports are unverified; installing a template does not change any certification or renewal cycle.</p>
  <div class="actions settings-action-group">
    <button class="primary" disabled={busy || pack !== null || editor !== null} onclick={pick}>Import JSON</button>
    <button disabled={busy || pack !== null || editor !== null} onclick={loadBundled}>Bundled templates</button>
    <button disabled={busy || pack !== null || editor !== null} onclick={loadOnline}>Browse online catalogue</button>
  </div>
  <div class="actions settings-action-group">
    <button disabled={busy || pack !== null || editor !== null} onclick={() => { editor = { initial: null, mode: 'new' }; }}>Create template</button>
    <button disabled={busy} onclick={() => run(refresh)}>Refresh</button>
    <button disabled={busy || entries.length === 0 || entries.length > 500} onclick={() => exportEntries(entries)}>Export all latest</button>
  </div>
  {#if entries.length > 500}<p class="muted">Packs are limited to 500 templates. Export individual entries.</p>{/if}
  {#if editor}
    <TemplateEditor initial={editor.initial} mode={editor.mode} {busy} onSave={save} onCancel={() => { editor = null; }} />
  {/if}
  {#if pack}
    <div class="template-preview">
      <h3>Review import ({pack.templates.length} revisions)</h3>
      <p class="muted">{previewOrigin === 'online' ? 'Downloaded from the project catalogue. The index signature and template SHA-256 digest were verified.' : previewOrigin === 'bundled' ? 'Bundled with this application; policies may have changed.' : 'Local file; provenance is unverified.'} Inspect requirements before importing.</p>
      <label for="template-preview-select">Template to review</label>
      <select id="template-preview-select" bind:value={previewIndex} disabled={busy}>
        {#each pack.templates as item, i}<option value={i}>{item.title} · r{item.revision}</option>{/each}
      </select>
      {#if preview}<TemplateDetails template={preview} />{/if}
      <div class="actions">
        <button class="primary" disabled={busy || !preview} onclick={() => install(true)}>Import selected template</button>
        {#if pack.templates.length > 1}<button disabled={busy} onclick={() => install()}>Import entire pack</button>{/if}
        <button disabled={busy} onclick={() => { pack = null; }}>Cancel</button>
      </div>
    </div>
  {/if}
  {#if onlineEntries !== null}
    <h3 class="template-heading">Online catalogue ({onlineEntries.length})</h3>
    <p class="muted">Signed project catalogue from GitHub. Import is optional and never changes recorded certification rules.</p>
    <div class="actions"><button disabled={busy || pack !== null || editor !== null} onclick={loadOnline}>Refresh online catalogue</button><button disabled={busy} onclick={() => { onlineEntries = null; }}>Close catalogue</button></div>
    <label for="online-template-search">Search online templates</label>
    <input id="online-template-search" type="search" bind:value={onlineSearch} placeholder="Name, provider, ID or type" />
    <div class="template-list">
      {#each onlineVisible as entry (`${entry.id}@${entry.revision}`)}
        <button disabled={busy || pack !== null || editor !== null} onclick={() => previewOnline(entry)}><span>{entry.title} · {entry.provider ?? entry.kind} · r{entry.revision}</span><small>{localStatus(entry)} · Preview</small></button>
      {:else}<p class="muted">No matching online templates.</p>{/each}
    </div>
  {/if}
  <h3 class="template-heading">Installed templates ({entries.length})</h3>
  <label for="template-search">Filter by template ID</label>
  <input id="template-search" type="search" bind:value={search} placeholder="e.g. provider.certification" />
  <div class="template-list">
    {#each visible as entry (entry[0])}
      <button class:chosen={selected?.id === entry[0] && selected?.revision === entry[1]} disabled={busy} onclick={() => inspect(entry)}><span>{entry[0]}</span><small>r{entry[1]}</small></button>
    {:else}<p class="muted">No matching templates.</p>{/each}
  </div>
  {#if selected}
    <label for="installed-revision">Installed revision</label>
    <select id="installed-revision" value={selected.revision} disabled={busy || editor !== null || pack !== null} onchange={(event) => { if (selected) void inspect([selected.id, Number(event.currentTarget.value)]); }}>
      {#each revisions as revision (revision)}<option value={revision}>r{revision}{revision === revisions[0] ? ' (latest)' : ''}</option>{/each}
    </select>
    <p class="muted">Viewing or exporting an older revision does not change saved certification rules.</p>
    <TemplateDetails template={selected} />
    <div class="actions"><button disabled={busy || pack !== null || editor !== null} onclick={() => { if (selected) editor = { initial: selected, mode: 'fork' }; }}>Save as custom</button>{#if selected.id.startsWith('custom.') && entries.some(([id, revision]) => id === selected?.id && revision === selected?.revision)}<button disabled={busy || pack !== null || editor !== null} onclick={() => { if (selected) editor = { initial: selected, mode: 'revise' }; }}>Edit custom template</button>{/if}<button disabled={busy} onclick={() => { if (selected) void exportEntries([[selected.id, selected.revision]]); }}>Export selected revision</button><button disabled={busy} onclick={() => { selected = null; }}>Close preview</button></div>
  {/if}
  {#if busy}<p role="status">Working with templates…</p>{/if}
  {#if error}<p role="alert">{error}</p>{/if}
  {#if message}<p class="status" role="status">{message}</p>{/if}
</section>
