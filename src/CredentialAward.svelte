<script lang="ts">
  import { onMount } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { localCivilToday } from './lib/credit-values.js';

  type Award = { id: string; title: string; completed_on: string };
  let { workspaceId, certificationId, issuedOn, archived }: { workspaceId: string; certificationId: string; issuedOn: string | null; archived: boolean } = $props();
  let award = $state<Award | null>(null);
  let busy = $state(false);
  let loaded = $state(false);
  let error = $state('');
  let confirming = $state(false);
  async function run(action: () => Promise<void>) {
    if (busy) return;
    busy = true; error = '';
    try { await action(); } catch (e) { error = String(e); } finally { busy = false; }
  }
  async function refresh() {
    award = await invoke<Award | null>('credential_award_get', { workspaceId, certificationId });
    loaded = true;
  }
  async function change(remove: boolean) {
    await run(async () => {
      award = await invoke<Award | null>('credential_award_change', { workspaceId, certificationId, asOf: localCivilToday(), remove });
      confirming = false;
    });
  }
  onMount(() => { void run(refresh); });
</script>

<details class="record-more">
  <summary>Certification award as learning credit</summary>
  <p class="muted">An award may be a separate credit source for another certification only when its issuer permits it. Preparation and exam credits must not be counted twice. No points are assigned automatically.</p>
  {#if award}
    <p>{award.title} · {award.completed_on}</p>
    <p class="muted">Available in Activities. Record credits there only if supported by the receiving program.</p>
    {#if confirming}<div class="actions"><button disabled={busy} onclick={() => change(true)}>Confirm removal</button><button onclick={() => { confirming = false; }}>Cancel</button></div>{:else}<button disabled={busy} onclick={() => { confirming = true; }}>Remove award activity</button>{/if}
  {:else if loaded && !archived}
    <button disabled={busy || !issuedOn || issuedOn > localCivilToday()} onclick={() => change(false)}>Record award activity</button>
    {#if !issuedOn}<p class="muted">Record the issue date first.</p>{/if}
  {/if}
  {#if !loaded && !busy}<button onclick={() => run(refresh)}>Retry</button>{/if}
  {#if busy}<p role="status" class="muted">Working…</p>{/if}
  {#if error}<p role="alert">{error}</p>{/if}
</details>
