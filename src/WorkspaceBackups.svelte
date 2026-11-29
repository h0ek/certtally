<script lang="ts">
  import { invoke } from '@tauri-apps/api/core';
  type Entry={id:string;name:string};
  type Counts={credentials:number;categories:number;programs:number;payments:number;allocations:number;evidence:number};
  type Imported=Entry & {counts:Counts;certifications:number;activities:number;evidence_imported:number;evidence_skipped:number;warnings:string[]};
  type Operation='backup'|'restore'|'copy'|'catalogueBackup'|'catalogueRestore'|'preview'|'legacyImport'|'legacyReview'|'workspaceExport';
  let {workspaceId,onRestored}: {workspaceId:string|null;onRestored:()=>void|Promise<void>}=$props();
  let busy=$state(false), error=$state(''), message=$state(''), confirming=$state<Operation|null>(null);
  let preview=$state<(Counts & {certifications:number;activities:number;previous_profiles:string[]})|null>(null), imported=$state<Imported|null>(null);
  let includeEvidence=$state(false), includeCatalogue=$state(true);
  const confirmations:Partial<Record<Operation,string>>={restore:'Restore a CertTally ZIP into a new workspace?',copy:'Create a separate copy of the active workspace, including evidence?',catalogueRestore:'Merge the selected catalogue backup? Existing revisions will not be overwritten. Any conflict cancels the entire import.',legacyImport:'Select the legacy database again. A new workspace will be created. If requested, you will also select the original evidence folder. Only files with matching SHA-256 will be copied. Legacy CPE allocations remain review-only. Keep the original database and evidence folder.'};
  async function run(operation:Operation){if(busy)return;busy=true;error='';message='';confirming=null;try{
    if(operation==='restore'||operation==='copy'){
      const result=operation==='restore'?await invoke<Entry|null>('backup_restore'):await invoke<Entry>('workspace_copy',{workspaceId});
      if(result){message=`Created ${result.name}. Select it in Settings → Profiles.`;await onRestored();}
    }else if(operation==='backup'){if(await invoke<boolean>('backup_create',{workspaceId,includeCatalogue}))message='Workspace backup saved.';}
    else if(operation==='catalogueBackup'){if(await invoke<boolean>('catalogue_backup'))message='All catalogue revisions saved.';}
    else if(operation==='catalogueRestore'){const result=await invoke<{added:number;unchanged:number}|null>('catalogue_restore');if(result)message=`Restored ${result.added} revisions; ${result.unchanged} already present. Refresh Template Manager to see them.`;}
    else if(operation==='preview'){preview=await invoke<NonNullable<typeof preview>|null>('legacy_preview');}
    else if(operation==='legacyReview'){if(await invoke<boolean>('legacy_allocation_export'))message='Legacy allocation review saved. No claims were created.';}
    else if(operation==='workspaceExport'){if(await invoke<boolean>('workspace_json_export',{workspaceId}))message='Workspace data exported as JSON.';}
    else if(operation==='legacyImport'){imported=await invoke<Imported|null>('legacy_import_extended',{includeEvidence});if(imported){message=`Imported into ${imported.name}. Select it in Settings → Profiles.`;await onRestored();}}
  }catch(e){error=String(e);}finally{busy=false;}}
</script>
<section><h2>Backup &amp; restore</h2><p class="muted">Export the active workspace, including its database and attached evidence. The archive is not encrypted. Restore and copy create separate workspaces; existing data is not overwritten.</p>
  <label><input type="checkbox" bind:checked={includeCatalogue} disabled={busy} /> Include the shared template catalogue in this backup</label>
  <div class="actions"><button class="primary" disabled={busy || !workspaceId} onclick={()=>run('backup')}>Create backup</button><button disabled={busy} onclick={()=>{confirming='restore';}}>Restore backup</button><button disabled={busy || !workspaceId} onclick={()=>{confirming='copy';}}>Copy workspace</button></div>
  <div class="settings-subsection"><h3>Data export</h3><p class="muted">Export structured workspace records, including relationships, claim history and evidence metadata. JSON is not a restorable backup and does not include attachment contents or the separate template catalogue. Keep exports private.</p><div class="actions"><button disabled={busy || !workspaceId} onclick={()=>run('workspaceExport')}>Export workspace JSON</button></div></div>
  <div class="settings-subsection"><h3>Template catalogue</h3><p class="muted">Restore template revisions from a catalogue JSON or a workspace ZIP that includes the catalogue. Matching revisions are merged when you choose Restore catalogue.</p>
  <div class="actions"><button disabled={busy} onclick={()=>run('catalogueBackup')}>Back up catalogue</button><button disabled={busy} onclick={()=>{confirming='catalogueRestore';}}>Restore catalogue</button></div>
  </div>
  <details class="settings-disclosure"><summary>Import from CPE Tracker (legacy Python version)</summary><p class="muted">Import records into a new workspace from the selected SQLite database. Keep the original database and evidence. Optional evidence migration copies only verified files from the folder you choose. Export historical allocations for review. The file includes source IDs and matching imported record IDs for each recognised profile. Review cycle dates and rules before relying on imported totals.</p>
    <label><input type="checkbox" bind:checked={includeEvidence} disabled={busy || confirming!==null} /> Include verified evidence files</label>
    <div class="actions"><button disabled={busy} onclick={()=>run('legacyReview')}>Export allocation review</button><button disabled={busy} onclick={()=>run('preview')}>Inspect database</button><button disabled={busy} onclick={()=>{confirming='legacyImport';}}>Import legacy database</button></div>
    {#if preview}<p>{preview.certifications} certifications · {preview.activities} activities · {preview.categories} categories · {preview.programs} renewal programs · {preview.payments} payments</p><p class="muted">Available for review: {preview.allocations} legacy allocations and {preview.evidence} attachments.</p>{#if preview.previous_profiles.length}<p>Previously imported into {preview.previous_profiles.join(', ')}.</p>{/if}{/if}
    {#if imported}<p>{imported.certifications} certifications and {imported.activities} activities imported.</p><p>{imported.evidence_imported} attachments copied · {imported.evidence_skipped} skipped.</p>{#each imported.warnings as warning}<p class="muted">{warning}</p>{/each}{/if}
  </details>
  {#if confirming}<div class="notice"><p>{confirmations[confirming]}</p><div class="actions"><button disabled={busy} onclick={()=>{if(confirming)void run(confirming);}}>Continue</button><button onclick={()=>{confirming=null;}}>Cancel</button></div></div>{/if}
  {#if busy}<p role="status">Working…</p>{/if}{#if error}<p role="alert">{error}</p>{/if}{#if message}<p role="status">{message}</p>{/if}
</section>
