<script lang="ts">
  import { invoke } from '@tauri-apps/api/core';
  type Entry = {id:string; label:string; owner:string; status:'verified'|'needs review'; detail:string};
  type Page = {rows:Entry[]; next_offset:number|null};
  let {workspaceId}: {workspaceId:string} = $props();
  type OrphanReview = {count:number;names:string[];nonregular_count:number};
  let result = $state<Page|null>(null);
  let orphans = $state<OrphanReview|null>(null);
  let recoverId = $state('');
  let message = $state('');
  let offset = $state(0);
  let busy = $state(false);
  let error = $state('');
  async function review(start:number){
    if(busy)return;
    busy=true;error='';message='';recoverId='';result=null;
    try{result=await invoke<Page>('evidence_review_page',{workspaceId,offset:start});offset=start;}
    catch(e){error=String(e);}
    finally{busy=false;}
  }
  async function recover(id:string){
    if(busy)return;
    busy=true;error='';message='';
    try{
      const restored=await invoke<boolean|null>('evidence_recover',{workspaceId,id});
      if(restored===null)return;
      recoverId='';
      result=null;
      result=await invoke<Page>('evidence_review_page',{workspaceId,offset});
      message=restored?'Original evidence recovered.':'Stored evidence already matches the original.';
    }catch(e){error=String(e);}
    finally{busy=false;}
  }
  async function scanOrphans(){
    if(busy)return;
    busy=true;error='';message='';orphans=null;
    try{orphans=await invoke<OrphanReview>('evidence_orphan_review',{workspaceId});}
    catch(e){error=String(e);}
    finally{busy=false;}
  }
</script>
<section>
  <h2>Evidence integrity review</h2>
  <p class="muted">Check stored files in this profile against their recorded SHA-256 and size, up to 25 at a time. This review is independent of report filters and does not establish authenticity or issuer approval. Results are not saved and may become outdated.</p>
  <div class="actions">
    <button disabled={busy} onclick={()=>review(0)}>{result ? 'Restart review' : 'Review stored files'}</button>
    {#if result && offset>0}<button disabled={busy} onclick={()=>review(Math.max(0,offset-25))}>Previous</button>{/if}
    {#if result?.next_offset != null}<button disabled={busy} onclick={()=>{if(result?.next_offset != null)void review(result.next_offset);}}>Next</button>{/if}
  </div>
  {#if busy}<p role="status">Working…</p>{/if}
  {#if error}<p role="alert">{error}</p>{/if}
  {#if result}
    <p role="status">{result.rows.length ? `Files ${offset+1}–${offset+result.rows.length}: ${result.rows.filter(row=>row.status==='verified').length} verified, ${result.rows.filter(row=>row.status!=='verified').length} need review.` : 'No files on this page.'}</p>
    {#if result.rows.length}<div class="report-table-wrap"><table class="report-table"><thead><tr><th scope="col">Evidence</th><th scope="col">Owner</th><th scope="col">Status</th><th scope="col">Details</th><th scope="col">Actions</th></tr></thead><tbody>{#each result.rows as row (row.id)}<tr><td>{row.label}</td><td>{row.owner}</td><td class={row.status==='verified'?'':'m4-danger'}>{row.status}</td><td>{row.detail}</td><td>{#if row.status!=='verified'}<button disabled={busy} onclick={()=>{recoverId=row.id;}}>Recover original</button>{#if recoverId===row.id}<p>Only the original SHA-256 and size are accepted. A damaged copy will be replaced.</p><div class="actions"><button disabled={busy} onclick={()=>recover(row.id)}>Select original file</button><button disabled={busy} onclick={()=>{recoverId='';}}>Cancel</button></div>{/if}{:else}—{/if}</td></tr>{/each}</tbody></table></div>{/if}
  {/if}
  {#if message}<p role="status">{message}</p>{/if}
  <div class="settings-subsection">
    <h3>Unlinked files</h3>
    <p class="muted">Find files in the profile's evidence folder that are not referenced by any attachment. They are not included in workspace backups. This scan does not read their contents, follow links, or delete anything.</p>
    <button disabled={busy} onclick={scanOrphans}>Scan for unlinked files</button>
    {#if orphans}
      <p role="status">{orphans.count} unlinked regular file(s); {orphans.nonregular_count} non-regular entries (including links or folders).</p>
      {#if orphans.names.length}<details><summary>File names ({orphans.names.length} of {orphans.count})</summary><ul>{#each orphans.names as name}<li class="storage-path">{name}</li>{/each}</ul></details>{/if}
      <p class="muted">Review these entries manually before moving or deleting anything. Scan results are not saved.</p>
    {/if}
  </div>
</section>
