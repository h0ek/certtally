<script lang="ts">
  import { scrollRegion } from './lib/scroll-region.js';
  import { reportPage } from './lib/report-values.js';

  let { name, columns, rows }: {name: string; columns: string[]; rows: (string | null)[][]} = $props();
  let page = $state(1);
  let current = $derived(reportPage(rows, page));
</script>

<div class="report-table-wrap" role="region" aria-label={`${name} table scroll area`} use:scrollRegion><table class="report-table" aria-label={name}><thead><tr>{#each columns as column}<th scope="col">{column}</th>{/each}</tr></thead><tbody>{#each current.rows as row}<tr>{#each row as value}<td>{value ?? '—'}</td>{/each}</tr>{/each}</tbody></table></div>
{#if current.pages > 1}
  <div class="report-pagination">
    <span class="muted" aria-live="polite">Rows {current.from}–{current.to} of {rows.length} · Page {current.page} of {current.pages}</span>
    <div class="actions"><button disabled={current.page <= 1} onclick={()=>page=current.page-1}>Previous</button><button disabled={current.page >= current.pages} onclick={()=>page=current.page+1}>Next</button></div>
  </div>
{/if}
