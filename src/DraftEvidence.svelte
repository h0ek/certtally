<script lang="ts">
  import { onDestroy } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { evidenceTypes } from './lib/evidence-types';
  let { workspaceId, kind, token = $bindable(null), types = $bindable([]), picking = $bindable(false) }: {workspaceId:string;kind:string;token:string|null;types:string[];picking:boolean} = $props();
  let names = $state<string[]>([]);
  let error = $state('');
  let mounted = true;
  async function discard(value:string) { await invoke('draft_evidence_discard',{workspaceId,kind,token:value}); }
  async function pick() {
    if (picking) return;
    picking = true;
    error = '';
    try {
      const result = await invoke<{token:string;names:string[]}|null>('draft_evidence_pick',{workspaceId,kind});
      if (result && mounted) { token = result.token; names = result.names; types = result.names.map(() => 'other'); }
      else if (result) await discard(result.token);
    } catch (e) { error = String(e); }
    finally { if (mounted) picking = false; }
  }
  async function clear() {
    try { if (token) await discard(token); token = null; names = []; types = []; }
    catch (e) { error = String(e); }
  }
  onDestroy(() => { mounted = false; picking = false; if (token) void discard(token).catch(() => {}); token = null; types = []; });
</script>
<div class="record-more">
  <button type="button" disabled={picking} onclick={pick}>{names.length ? 'Change attachments' : 'Choose attachments'}</button>
  {#if names.length}<button type="button" disabled={picking} onclick={clear}>Clear selection</button><div class="record-grid">{#each names as name, index}<label>{name}<select aria-label={'Evidence category for '+name} bind:value={types[index]}>{#each evidenceTypes as type}<option value={type.value}>{type.label}</option>{/each}</select></label>{/each}</div>{/if}
  {#if error}<p role="alert">{error}</p>{/if}
</div>
