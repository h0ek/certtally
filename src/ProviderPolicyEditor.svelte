<script lang="ts">
  import { feeScopes, renewalAnchors, routeKinds } from './lib/provider-policy-editor.js';
  import type { PolicyDraft } from './lib/provider-policy-editor.js';
  let { draft = $bindable(), busy }: { draft: PolicyDraft; busy: boolean } = $props();
  const label = (value: string) => value.replaceAll('_', ' ');
</script>
<details class="record-more">
  <summary>Provider policy and eligibility</summary>
  <p class="muted">Record the applicable issuer rules. Notes and conditions are guidance only; they do not automatically approve credits or renew a certification.</p>
  <label class="record-check"><input type="checkbox" bind:checked={draft.enabled} disabled={busy} /> Include provider policy</label>
  {#if draft.enabled}
    <div class="template-editor-grid">
      <label>Fee scope<select bind:value={draft.feeScope} disabled={busy}>{#each feeScopes as scope}<option value={scope}>{label(scope)}</option>{/each}</select></label>
      <label>Renewal date anchor<select bind:value={draft.renewalAnchor} disabled={busy}>{#each renewalAnchors as anchor}<option value={anchor}>{label(anchor)}</option>{/each}</select></label>
    </div>
    <h4>Conditional or alternative fees</h4>
    {#each draft.options as option, i}
      <div class="record-more">
        <label>Condition<input bind:value={option.condition} maxlength="500" disabled={busy} /></label>
        <div class="template-editor-grid">
          <label>Amount<input bind:value={option.amount} inputmode="decimal" disabled={busy} /></label>
          <label>Currency<input bind:value={option.currency} maxlength="3" disabled={busy} /></label>
          <label>Decimal places<input bind:value={option.exponent} inputmode="numeric" disabled={busy} /></label>
        </div>
        <button type="button" disabled={busy} onclick={() => { draft.options.splice(i, 1); }}>Remove fee option {i + 1}</button>
      </div>
    {/each}
    <button type="button" disabled={busy || draft.feeScope === 'none' || draft.options.length >= 16} onclick={() => { draft.options.push({ condition: '', amount: '', currency: 'USD', exponent: '2' }); }}>Add fee option</button>
    <h4>Renewal routes</h4>
    {#each draft.routes as route, i}
      <div class="record-more">
        <label>Route<select bind:value={route.kind} disabled={busy}>{#each routeKinds as kind}<option value={kind}>{label(kind)}</option>{/each}</select></label>
        <label>Requirements or conditions<input bind:value={route.description} maxlength="1000" disabled={busy} /></label>
        <button type="button" disabled={busy} onclick={() => { draft.routes.splice(i, 1); }}>Remove route {i + 1}</button>
      </div>
    {/each}
    <button type="button" disabled={busy || draft.routes.length >= 16} onclick={() => { draft.routes.push({ kind: 'credits', description: '' }); }}>Add renewal route</button>
    <h4>Eligibility and other policy notes</h4>
    <p class="muted">For example: eligible activity types, excluded training, conversion ratios, limits or evidence required. Category limits and credit claims are managed separately per cycle.</p>
    {#each draft.notes as _, i}
      <div class="record-more">
        <label>Note {i + 1}<input bind:value={draft.notes[i]} maxlength="1000" disabled={busy} /></label>
        <button type="button" disabled={busy} onclick={() => { draft.notes.splice(i, 1); }}>Remove note {i + 1}</button>
      </div>
    {/each}
    <button type="button" disabled={busy || draft.notes.length >= 16} onclick={() => { draft.notes.push(''); }}>Add eligibility note</button>
  {/if}
</details>
