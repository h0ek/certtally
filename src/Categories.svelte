<script lang="ts">
  import { onMount } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  type Category = { id: number; name: string };
  let { workspaceId }: { workspaceId: string } = $props();
  let categories = $state<Category[]>([]);
  let name = $state('');
  let selected = $state<number | null>(null);
  let rename = $state('');
  let confirm = $state(false);
  let busy = $state(false);
  let error = $state('');
  async function refresh() { categories = await invoke<Category[]>('certification_categories', { workspaceId }); }
  async function run(action: () => Promise<void>) {
    if (busy) return;
    busy = true; error = '';
    try { await action(); await refresh(); } catch (e) { error = String(e); } finally { busy = false; }
  }
  onMount(() => { void run(async () => {}); });
</script>
<section class="certifications-page">
  <h2>Categories</h2><p class="muted">Categories are shared by certifications and activities within this workspace.</p>
  <form class="workspace-form" onsubmit={(e) => { e.preventDefault(); void run(async () => { await invoke('category_create', { workspaceId, name }); name = ''; }); }}>
    <label for="category-name">New category</label><div class="workspace-fields"><input id="category-name" maxlength="120" required bind:value={name} disabled={busy} /><button class="primary" type="submit" disabled={busy || !name.trim()}>Create</button></div>
  </form>
  {#each categories as item (item.id)}
    <div class="setting"><span>{item.name}</span><button disabled={busy} onclick={() => { selected = item.id; rename = item.name; confirm = false; error = ''; }}>Manage</button></div>
    {#if selected === item.id}
      <form class="workspace-form" onsubmit={(e) => { e.preventDefault(); void run(async () => { await invoke('category_rename', { workspaceId, id: item.id, name: rename }); selected = null; }); }}>
        <label>Rename category<input maxlength="120" required bind:value={rename} disabled={busy} /></label><div class="actions"><button type="submit" disabled={busy || !rename.trim()}>Rename</button><button type="button" disabled={busy} onclick={() => { confirm = true; }}>Delete</button><button type="button" disabled={busy} onclick={() => { selected = null; }}>Cancel</button></div>
      </form>
      {#if confirm}<div class="notice"><p>Delete this category? Categories in use cannot be deleted.</p><button disabled={busy} onclick={() => run(async () => { await invoke('category_delete', { workspaceId, id: item.id }); selected = null; confirm = false; })}>Confirm delete</button></div>{/if}
    {/if}
  {/each}
  {#if error}<p role="alert">{error}</p>{/if}
</section>
