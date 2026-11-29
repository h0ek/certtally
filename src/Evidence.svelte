<script lang="ts">
  import { invoke } from '@tauri-apps/api/core';
  type Entry = {id:string; label:string; original_name:string; extension:string; evidence_type:string; sha256:string; size_bytes:number; notes:string|null; verification_url:string|null};
  let {workspaceId, kind, ownerId}: {workspaceId:string;kind:string;ownerId:string} = $props();
  let records=$state<Entry[]>([]), busy=$state(false), error=$state(''), message=$state('');
  let editing=$state<Entry|null>(null), removeId=$state(''), recoverId=$state('');
  let integrity=$state<Record<string, {ok:boolean; detail:string}>>({});
  import { evidenceTypes as types } from './lib/evidence-types';
  let attachmentType=$state('');
  const typeLabel=(value:string)=>types.find(item=>item.value===value)?.label??value;
  async function refresh(){recoverId='';records=await invoke<Entry[]>('evidence_list',{workspaceId,kind,id:ownerId});integrity={};}
  async function run(action:()=>Promise<void>){if(busy)return;busy=true;error='';message='';try{await action();}catch(e){error=String(e);}finally{busy=false;}}
  function attach(){void run(async()=>{const result=await invoke<{attached:number;errors:string[]}|null>('evidence_attach_batch',{workspaceId,kind,id:ownerId,evidenceType:attachmentType|| (kind==='fee'?'payment':'other')});if(result){await refresh();message=`Attached ${result.attached} file(s).`;if(result.errors.length)error=result.errors.join('\n');}});}
  function copyText(value:string,label:string){void run(async()=>{if(!navigator.clipboard)throw new Error('Clipboard unavailable. Select the displayed text and copy it manually.');try{await navigator.clipboard.writeText(value);message=`${label} copied.`;}catch{throw new Error('Clipboard unavailable. Select the displayed text and copy it manually.');}});}
  function save(){const entry=editing;if(!entry)return;void run(async()=>{await invoke('evidence_update',{workspaceId,id:entry.id,label:entry.label,evidenceType:entry.evidence_type,notes:entry.notes?.trim()||null,verificationUrl:entry.verification_url?.trim()||null});editing=null;await refresh();message='Evidence details saved.';});}
  async function verifyOne(id:string){
    try {await invoke('evidence_verify',{workspaceId,id});integrity={...integrity,[id]:{ok:true,detail:'SHA-256 and size match.'}};}
    catch(e){integrity={...integrity,[id]:{ok:false,detail:String(e)}};}
  }
  function recover(id:string){void run(async()=>{const restored=await invoke<boolean|null>('evidence_recover',{workspaceId,id});if(restored===null)return;recoverId='';await verifyOne(id);message=restored?'Original evidence recovered.':'Stored evidence already matches the original.';});}
  function verifyAll(){void run(async()=>{integrity={};for(const item of records)await verifyOne(item.id);const failed=Object.values(integrity).filter(item=>!item.ok).length;message=`Verified ${records.length-failed} of ${records.length} attached files. ${failed} need attention.`;});}
  function action(command:string,id:string){void run(async()=>{const result=await invoke<boolean|void>(command,{workspaceId,id});if(command==='evidence_export'&&result)message='Evidence exported.';if(command==='evidence_delete'){removeId='';await refresh();message=result?'Evidence removed.':'Record removed, but the file could not be deleted. Local cleanup is required.';}});}
</script>
<details class="record-more" ontoggle={(event)=>{if(event.currentTarget.open)void run(refresh);}}>
  <summary>Attachments &amp; evidence</summary>
  <p class="muted">Attach multiple files and classify each one. PDF, PNG, JPEG, WebP and TXT can be opened; unrecognized files are stored as binary and can be exported. A verification link is optional and is never fetched automatically.</p>
  <label>Attachment type<select disabled={busy} value={attachmentType||(kind==='fee'?'payment':'other')} onchange={(event)=>{attachmentType=event.currentTarget.value;}}>{#each types as type}<option value={type.value}>{type.label}</option>{/each}</select></label>
  <div class="actions"><button disabled={busy} onclick={attach}>Attach files</button><button disabled={busy} onclick={()=>run(refresh)}>Refresh</button><button disabled={busy||!records.length} onclick={verifyAll}>Verify all</button></div>
  {#each records as item (item.id)}
    <div class="record-hint"><div class="m4-full"><strong>{item.label}</strong><p class="muted">{typeLabel(item.evidence_type)} · {Math.ceil(item.size_bytes/1024)} KiB · {item.original_name}</p>
      {#if item.verification_url}<p class="muted storage-path">Verification: {item.verification_url}</p><button disabled={busy} onclick={()=>copyText(item.verification_url??'','Verification URL')}>Copy verification URL</button>{/if}
      {#if item.notes}<p class="record-notes">{item.notes}</p>{/if}
      <details><summary>SHA-256</summary><p class="storage-path">{item.sha256}</p><button disabled={busy} onclick={()=>copyText(item.sha256,'SHA-256')}>Copy SHA-256</button></details>
      <div class="actions"><button disabled={busy||item.extension==='bin'} onclick={()=>action('evidence_open',item.id)}>Open</button><button disabled={busy} onclick={()=>run(()=>verifyOne(item.id))}>Verify</button><button disabled={busy} onclick={()=>{recoverId=item.id;removeId='';editing=null;}}>Recover original</button><button disabled={busy} onclick={()=>action('evidence_export',item.id)}>Export</button><button disabled={busy} onclick={()=>action('evidence_open_directory',item.id)}>Open folder</button><button disabled={busy} onclick={()=>{editing={...item};removeId='';recoverId='';}}>Edit</button><button disabled={busy} onclick={()=>{removeId=item.id;editing=null;recoverId='';}}>Remove</button></div>
      {#if integrity[item.id]}<p class={integrity[item.id].ok ? 'muted' : 'm4-danger'} role="status">{integrity[item.id].detail}</p>{/if}
      {#if recoverId===item.id}<p>Select an original copy. Only a file matching the recorded SHA-256 and size will be accepted. A damaged stored copy will be replaced; the attachment details will remain unchanged.</p><div class="actions"><button disabled={busy} onclick={()=>recover(item.id)}>Select original file</button><button disabled={busy} onclick={()=>{recoverId='';}}>Cancel</button></div>{/if}
      {#if removeId===item.id}<p>Remove this attachment and its stored copy?</p><div class="actions"><button disabled={busy} onclick={()=>action('evidence_delete',item.id)}>Confirm removal</button><button onclick={()=>{removeId='';}}>Cancel</button></div>{/if}
    </div></div>
  {:else}<p class="muted">No evidence attached.</p>{/each}
  {#if Object.keys(integrity).length}<p class="muted">Results reflect the last integrity check only, not issuer acceptance or the authenticity of a document.</p>{/if}
  {#if editing}<form onsubmit={(e)=>{e.preventDefault();save();}}><fieldset disabled={busy}>
    <label>Label<input required maxlength="255" bind:value={editing.label}/></label>
    <label>Type<select bind:value={editing.evidence_type}>{#each types as type}<option value={type.value}>{type.label}</option>{/each}</select></label>
    <label>Verification URL (optional)<input type="url" maxlength="2048" placeholder="https://…" value={editing.verification_url??''} oninput={(event)=>{if(editing)editing.verification_url=event.currentTarget.value;}} /></label>
    <label>Notes<textarea rows="2" maxlength="20000" value={editing.notes??''} oninput={(event)=>{if(editing)editing.notes=event.currentTarget.value;}}></textarea></label>
    <div class="actions"><button class="primary" type="submit">Save</button><button type="button" onclick={()=>{editing=null;}}>Cancel</button></div>
  </fieldset></form>{/if}
  {#if busy}<p role="status">Working…</p>{/if}{#if error}<p class="record-notes" role="alert">{error}</p>{/if}{#if message}<p role="status">{message}</p>{/if}
</details>
