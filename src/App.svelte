<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { getVersion } from '@tauri-apps/api/app';
  import { invoke } from '@tauri-apps/api/core';
  import { openUrl } from '@tauri-apps/plugin-opener';
  import { LayoutDashboard, Award, BookOpen, ChartNoAxesCombined, Settings, ExternalLink, RefreshCw } from '@lucide/svelte';
  import { normalizeTheme, normalizeStartupCheck, normalizeReminders, normalizeRenewalWindow } from './lib/preferences.js';
  import { chooseWorkspaceId } from './lib/workspace-selection.js';
  import logo from './assets/icon.png';
  import TemplateManager from './TemplateManager.svelte';
  import Certifications from './Certifications.svelte';
  import Activities from './Activities.svelte';
  import Categories from './Categories.svelte';
  import Payments from './Payments.svelte';
  import WorkspaceBackups from './WorkspaceBackups.svelte';
  import ReportView from './ReportView.svelte';
  import { nextTabIndex } from './lib/keyboard-navigation.js';
  import { localCivilToday } from './lib/credit-values.js';

  const repository = 'https://github.com/h0ek/certtally';
  const pages = [
    { name: 'Dashboard', icon: LayoutDashboard, description: 'Certification progress and upcoming renewals.' },
    { name: 'Certifications', icon: Award, description: 'Credentials, renewal cycles, fees and evidence.' },
    { name: 'Activities', icon: BookOpen, description: 'Learning, exams and continuing education.' },
    { name: 'Reports', icon: ChartNoAxesCombined, description: 'Analytics, audit records and exports.' },
    { name: 'Settings', icon: Settings, description: 'Application preferences, profiles and local data.' },
  ] as const;
  type Page = (typeof pages)[number]['name'];
  type UpdateStatus = { available: boolean; latest: string; artifact: { target: string; filename: string; size: number; sha256: string } | null };
  type WorkspaceEntry = { id: string; name: string };
  type WorkspaceProfile = WorkspaceEntry & { archived: boolean; demo: boolean; error?: string | null };
  const personalId = "00000000-0000-4000-8000-000000000001";
  let profiles = $state<WorkspaceProfile[]>([]);
  let archiveAction = $state<"archive" | "reset" | null>(null);
  let removalTarget = $state<WorkspaceProfile | null>(null);
  let removalConfirmation = $state('');
  let removalAcknowledged = $state(false);
  let removalResidues = $state<string[]>([]);
  type RemovalResult = { remainingPath: string | null; warning: string | null };
  type StorageInfo = WorkspaceEntry & { schemaVersion: number; databasePath: string };
  let workspaces = $state<WorkspaceEntry[]>([]);
  let workspaceSelection = $state('');
  let newWorkspaceName = $state('');
  let renameName = $state('');
  let storageMessage = $state('');
  let storage = $state<StorageInfo | null>(null);
  let currentProfile = $derived(profiles.find(entry => entry.id === storage?.id));
  let storageError = $state('');
  let storageLoading = $state(false);
  let activityDraft = $state(false);
  let certificationDraft = $state(false);
  let page = $state<Page>('Dashboard');
  const settingsSections = ['General', 'Profiles', 'Categories', 'Payments', 'Backups', 'Templates', 'About & updates'] as const;
  type SettingsSection = (typeof settingsSections)[number];
  let settingsSection = $state<SettingsSection>('General');
  const settingsTabId = (index: number) => `settings-tab-${index}`;
  const settingsPanelId = (index: number) => `settings-panel-${index}`;
  async function settingsKeydown(event: KeyboardEvent, index: number) {
    if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
    const next = nextTabIndex(index, settingsSections.length, event.key);
    if (next === null) return;
    event.preventDefault();
    selectSettings(settingsSections[next]);
    await tick();
    document.getElementById(settingsTabId(next))?.focus();
  }
  function selectSettings(section: SettingsSection) {
    if (section !== 'Profiles') cancelRemoval();
    settingsSection = section;
  }
  let theme = $state<'system' | 'light' | 'dark'>('system');
  let startupCheck = $state(false);
  let reminders = $state(true);
  let renewalWindow = $state(90);
  let mainHeading = $state<HTMLHeadingElement>();
  let pointerNavigation = $state(false);
  let mainContent = $state<HTMLElement>();
  function skipToContent(event: MouseEvent) {
    event.preventDefault();
    mainContent?.focus();
    mainContent?.scrollIntoView({block: 'start'});
  }
  let version = $state('Unavailable');
  let checking = $state(false);
  let verifyingUpdate = $state(false);
  let downloadingUpdate = $state(false);
  let installingUpdate = $state(false);
  let installedUpdate = $state(false);
  let installTarget = $state<string | null>(null);
  let installConfirmed = $state(false);
  let downloadedTag = $state<string | null>(null);
  const updateBusy = $derived(checking || verifyingUpdate || downloadingUpdate || installingUpdate || installedUpdate);
  let verificationMessage = $state('');
  let update = $state<UpdateStatus | null>(null);
  let message = $state('');
  let preferenceError = $state('');
  const selected = $derived(pages.find((item) => item.name === page) ?? pages[0]);

  function readPreference(key: string): string | null {
    try { return localStorage.getItem(key); } catch { return null; }
  }

  function savePreference(key: string, value: string) {
    try { localStorage.setItem(key, value); preferenceError = ''; }
    catch { preferenceError = 'Could not save preferences.'; }
  }

  function setTheme(value: unknown) {
    theme = normalizeTheme(value);
    document.documentElement.dataset.theme = theme;
    savePreference('certtally.theme', theme);
  }

  async function navigate(next: Page, section?: SettingsSection, event?: MouseEvent) {
    if (next !== 'Settings') cancelRemoval();
    if (section) selectSettings(section);
    if (page === next) return;
    pointerNavigation = (event?.detail ?? 0) > 0;
    page = next;
    await tick();
    mainHeading?.focus();
    window.scrollTo({top: 0});
  }

  async function checkUpdates() {
    if (updateBusy) return;
    checking = true;
    verificationMessage = '';
    installTarget = null;
    installConfirmed = false;
    downloadedTag = null;
    message = 'Checking for updates…';
    update = null;
    try {
      update = await invoke<UpdateStatus>('check_update');
      message = update.available ? `Version ${update.latest} has a verified release manifest.` : 'GitHub does not advertise a newer stable release.';
    } catch (error) {
      message = String(error);
    } finally { checking = false; }
  }

  async function openRelease() {
    if (!update?.artifact) return;
    try { await invoke('open_release_page', { tag: update.latest }); }
    catch (error) { verificationMessage = String(error); }
  }

  async function verifyUpdate() {
    if (updateBusy || !update?.artifact) return;
    verifyingUpdate = true;
    verificationMessage = 'Checking the selected file…';
    try {
      const filename = await invoke<string | null>('verify_update_file', { tag: update.latest });
      verificationMessage = filename ? `${filename}: size and SHA-256 match the signed manifest. The file was not executed or installed.` : 'Verification cancelled.';
    } catch (error) { verificationMessage = String(error); }
    finally { verifyingUpdate = false; }
  }

  async function downloadUpdate() {
    if (updateBusy || !update?.artifact) return;
    downloadingUpdate = true;
    installTarget = null;
    installConfirmed = false;
    downloadedTag = null;
    verificationMessage = 'Downloading and verifying the signed release artifact…';
    try {
      const result = await invoke<{ filename: string; directory: string; reused: boolean }>('download_update', { tag: update.latest });
      downloadedTag = update.latest;
      verificationMessage = `${result.reused ? 'Previously downloaded file verified' : 'Download verified'}: ${result.filename}. Saved in ${result.directory}. No installation or execution was performed.`;
      if (update.artifact.target === 'linux-x86_64' || update.artifact.target === 'windows-x86_64') {
        try { installTarget = await invoke<string | null>(update.artifact.target === 'windows-x86_64' ? 'windows_install_target' : 'appimage_install_target'); }
        catch (error) { verificationMessage += ` In-place installation unavailable: ${String(error)}`; }
      }
    } catch (error) { verificationMessage = String(error); }
    finally { downloadingUpdate = false; }
  }

  async function installAppImage() {
    if (updateBusy || !update?.artifact || downloadedTag !== update.latest || !installTarget || !installConfirmed) return;
    installingUpdate = true;
    installConfirmed = false;
    verificationMessage = 'Re-verifying and replacing the AppImage…';
    try {
      const result = await invoke<{ target: string; backup: string; warning: string | null }>('install_appimage_update', { tag: update.latest, target: installTarget });
      installedUpdate = true;
      installTarget = null;
      verificationMessage = `AppImage replaced at ${result.target}. Previous version retained at ${result.backup}. Save your work, close CertTally and reopen the same AppImage. If the new version fails to start, close it and restore the previous file manually. ${result.warning ?? ''}`;
    } catch (error) { verificationMessage = String(error); }
    finally { installingUpdate = false; }
  }

  async function installWindows() {
    if (updateBusy || update?.artifact?.target !== 'windows-x86_64' || downloadedTag !== update.latest || !installTarget || !installConfirmed) return;
    installingUpdate = true;
    installConfirmed = false;
    verificationMessage = 'Re-verifying and preparing the Windows update…';
    try {
      await invoke('install_windows_update', { tag: update.latest, target: installTarget });
      installedUpdate = true;
      installTarget = null;
      verificationMessage = 'Update scheduled. Save your work and close CertTally normally within three minutes. Wait for the Windows update result before reopening the same EXE. The previous version will be retained if replacement proceeds.';
    } catch (error) { verificationMessage = String(error); }
    finally { installingUpdate = false; }
  }

  function canLeaveProfile() {
    return !(activityDraft || certificationDraft) || window.confirm('Discard the unsaved record draft and switch profiles?');
  }

  function selectStorage(info: StorageInfo) {
    if (info.id !== storage?.id) { activityDraft = false; certificationDraft = false; }
    archiveAction = null;
    cancelRemoval();
    storage = info;
    workspaceSelection = info.id;
    renameName = info.name;
    savePreference('certtally.workspace', info.id);
  }

  async function withStorage(operation: () => Promise<void>) {
    if (storageLoading) return;
    storageLoading = true;
    storageError = '';
    storageMessage = '';
    try { await operation(); }
    catch (error) { storageError = String(error); }
    finally { workspaceSelection = storage?.id ?? ''; storageLoading = false; }
  }

  async function loadStorage() {
    await withStorage(async () => {
      const remembered = storage?.id ?? readPreference('certtally.workspace');
      await refreshProfiles();
      const id = chooseWorkspaceId(workspaces, remembered);
      if (!id) {
        storage = null;
        throw new Error('Default workspace is unavailable. Select another profile or restore a backup.');
      }
      const info = await invoke<StorageInfo>('storage_info', { id });
      selectStorage(info);
      await refreshRemovalResidues();
      if (remembered && remembered !== id) storageMessage = 'Previous workspace is unavailable. The default workspace is selected.';
    });
  }

  async function switchWorkspace(id: string) {
    if (id === storage?.id) return;
    if (!canLeaveProfile()) { workspaceSelection = storage?.id ?? ''; return; }
    await withStorage(async () => {
      const info = await invoke<StorageInfo>('storage_info', { id });
      selectStorage(info);
    });
  }

  async function createWorkspace() {
    const name = newWorkspaceName.trim();
    if (!name) return;
    await withStorage(async () => {
      const entry = await invoke<WorkspaceEntry>('create_workspace', { name });
      workspaces = [...workspaces, entry];
      profiles = [...profiles, {...entry, archived: false, demo: false}];
      newWorkspaceName = '';
      storageMessage = `Created workspace: ${entry.name}. Select it to switch.`;
    });
  }

  async function createDemo() {
    if (!canLeaveProfile()) return;
    await withStorage(async () => {
      const entry = await invoke<WorkspaceEntry>('demo_create', {asOf: localCivilToday()});
      const info = await invoke<StorageInfo>('storage_info', {id: entry.id});
      workspaces = [...workspaces, entry];
      profiles = [...profiles, {...entry, archived: false, demo: true}];
      selectStorage(info);
      storageMessage = 'Created a separate fictional demo workspace.';
    });
  }

  async function refreshProfiles() {
    profiles = await invoke<WorkspaceProfile[]>('workspace_profiles');
    workspaces = profiles.filter(entry => !entry.archived && !entry.error);
  }

  async function changeArchive() {
    const current = storage;
    const action = archiveAction;
    if ((activityDraft || certificationDraft) && !canLeaveProfile()) return;
    if (!current || current.id === personalId || !action || (action === 'reset' && !currentProfile?.demo)) return;
    await withStorage(async () => {
      const next = action === 'reset'
        ? await invoke<WorkspaceEntry>('demo_create', {asOf: localCivilToday()})
        : {id: personalId};
      const info = await invoke<StorageInfo>('storage_info', {id: next.id});
      try {
        await invoke('workspace_set_archived', {id: current.id, archived: true});
      } catch (error) {
        await refreshProfiles();
        throw new Error(`Could not archive previous workspace. All profiles were retained. ${String(error)}`);
      }
      selectStorage(info);
      await refreshProfiles();
      storageMessage = action === 'reset' ? 'Fresh demo created. Previous demo archived and recoverable.' : 'Workspace archived. No data deleted.';
    });
  }

  async function restoreProfile(id: string) {
    await withStorage(async () => {
      await invoke('workspace_set_archived', {id, archived: false});
      await refreshProfiles();
      storageMessage = 'Workspace restored to the active list.';
    });
  }

  function cancelRemoval() {
    removalTarget = null;
    removalConfirmation = '';
    removalAcknowledged = false;
  }

  function beginRemoval(entry: WorkspaceProfile) {
    if (storageLoading || !entry.archived || entry.id === personalId || entry.id === storage?.id) return;
    cancelRemoval();
    removalTarget = entry;
  }

  async function refreshRemovalResidues() {
    removalResidues = await invoke<string[]>('workspace_removal_residues');
  }

  async function backupArchived(entry: WorkspaceProfile) {
    await withStorage(async () => {
      const saved = await invoke<boolean>('workspace_archived_backup', { id: entry.id, name: entry.name });
      if (saved) storageMessage = 'Archived workspace backup saved. Unlinked files are not included.';
    });
  }

  async function removeArchived() {
    const entry = removalTarget;
    if (!entry || !removalAcknowledged || removalConfirmation !== entry.name || entry.id === storage?.id || entry.id === personalId) return;
    await withStorage(async () => {
      const result = await invoke<RemovalResult>('workspace_remove_archived', { id: entry.id, confirmation: removalConfirmation, acknowledged: removalAcknowledged });
      cancelRemoval();
      profiles = profiles.filter(profile => profile.id !== entry.id);
      workspaces = workspaces.filter(profile => profile.id !== entry.id);
      if (result.remainingPath) {
        removalResidues = [...new Set([...removalResidues, result.remainingPath])];
        storageError = `Workspace detached, but file removal was incomplete: ${result.warning ?? 'Unknown error'}. Inspect ${result.remainingPath}.`;
      } else {
        storageMessage = 'Archived workspace and its local files deleted.';
      }
      await refreshProfiles();
      await refreshRemovalResidues();
    });
  }

  async function renameWorkspace() {
    const current = storage;
    const name = renameName.trim();
    if (!current || !name || name === current.name) return;
    await withStorage(async () => {
      const entry = await invoke<WorkspaceEntry>('rename_workspace', { id: current.id, name });
      workspaces = workspaces.map((item) => item.id === entry.id ? entry : item);
      profiles = profiles.map(item => item.id === entry.id ? {...item, name: entry.name} : item);
      selectStorage({ ...current, name: entry.name });
      storageMessage = 'Workspace renamed.';
    });
  }

  async function openLink(url: string) {
    try { await openUrl(url); }
    catch { message = 'Could not open your browser.'; }
  }

  onMount(() => {
    theme = normalizeTheme(readPreference('certtally.theme'));
    document.documentElement.dataset.theme = theme;
    startupCheck = normalizeStartupCheck(readPreference('certtally.startupCheck'));
    reminders = normalizeReminders(readPreference('certtally.reminders'));
    renewalWindow = normalizeRenewalWindow(readPreference('certtally.renewalWindow'));
    void getVersion().then((value) => { version = value; }).catch(() => {});
    void loadStorage();
    if (startupCheck) void checkUpdates();
  });
</script>

<a class="skip-link" href="#main-content" onclick={skipToContent}>Skip to content</a>
<div class="shell">
  <aside>
    <div class="brand"><img src={logo} alt="" /><span>CertTally</span></div>
    <nav class="main-navigation" aria-label="Main navigation">
      {#each pages as item}
        <button class:active={page === item.name} aria-current={page === item.name ? 'page' : undefined} onclick={(event) => { void navigate(item.name, undefined, event); }}>
          <item.icon size={19} strokeWidth={1.8} aria-hidden="true" /> <span>{item.name}</span>
        </button>
      {/each}
    </nav>
    <div class="sidebar-footer">Local-first · {version}</div>
  </aside>
  <main id="main-content" bind:this={mainContent} tabindex="-1">
    <header><div><h1 bind:this={mainHeading} tabindex="-1" class:pointer-navigation={pointerNavigation}>{selected.name}</h1><p>{selected.description}</p></div><span class="version" aria-live="polite" aria-atomic="true" title={storage ? `Profile: ${storage.name}` : 'No active profile'}>Profile: {storage?.name ?? 'None'}</span></header>
    {#if page !== 'Settings' && storageError}
      <div class="notice" role="alert">Local storage is unavailable. <button class="text-button" onclick={(event) => { void navigate('Settings', 'Profiles', event); }}>View details</button></div>
    {/if}
    {#if page !== 'Settings' && update?.available}
      <div class="notice" role="status">{message} <button class="text-button" onclick={(event) => { void navigate('Settings', 'About & updates', event); }}>View update</button></div>
    {/if}
    {#if preferenceError}<div class="notice" role="alert">{preferenceError}</div>{/if}
    {#if page === 'Settings'}
      <div class="settings-tabs" role="tablist" aria-label="Settings sections">
        {#each settingsSections as item, index}
          <button type="button" role="tab" id={settingsTabId(index)} aria-controls={settingsPanelId(index)} class:active={settingsSection === item} aria-selected={settingsSection === item} tabindex={settingsSection === item ? 0 : -1} onclick={() => selectSettings(item)} onkeydown={(event) => { void settingsKeydown(event, index); }}>{item}</button>
        {/each}
      </div>
      <div class="settings-panel" role="tabpanel" id={settingsPanelId(0)} aria-labelledby={settingsTabId(0)} tabindex="0" hidden={settingsSection !== 'General'}>
      <section id="settings-appearance"><h2>Appearance</h2><div class="setting"><label for="theme">Theme</label><select id="theme" value={theme} onchange={(event) => setTheme(event.currentTarget.value)}><option value="system">System</option><option value="light">Light</option><option value="dark">Dark</option></select></div></section>
      <section id="settings-reminders"><h2>Reminders</h2><label class="setting"><span>Show dashboard reminders<small>Local renewal, fee and evidence reminders while viewing the dashboard. No network connection or background service.</small></span><input type="checkbox" checked={reminders} onchange={(event) => { reminders = event.currentTarget.checked; savePreference('certtally.reminders', String(reminders)); }} /></label><div class="setting"><label for="renewal-window">Certification reminder window</label><select id="renewal-window" value={renewalWindow} onchange={(event)=>{renewalWindow=normalizeRenewalWindow(event.currentTarget.value);savePreference('certtally.renewalWindow',String(renewalWindow));}}>{#each [30,60,90,120,180] as days}<option value={days}>{days} days</option>{/each}</select></div><p class="muted">Applies to certification reminders. Expired and due-today certifications remain urgent. Fee reminders retain a 30-day window.</p></section>
      </div>
      <div class="settings-panel" role="tabpanel" id={settingsPanelId(1)} aria-labelledby={settingsTabId(1)} tabindex="0" hidden={settingsSection !== 'Profiles'}>
      <section id="settings-storage"><h2>Profiles &amp; local storage</h2>
        {#each profiles.filter(entry => entry.error) as entry (entry.id)}
          <p role="alert">Unavailable profile {entry.id}: {entry.error}</p>
        {/each}
        {#if workspaces.length}
          <div class="setting"><label for="workspace-select">Active workspace</label>
            <select id="workspace-select" class="workspace-select" bind:value={workspaceSelection} disabled={storageLoading} onchange={(event) => { void switchWorkspace(event.currentTarget.value); }}>
              {#if !storage}<option value="">Select a workspace</option>{/if}
              {#each workspaces as entry (entry.id)}<option value={entry.id}>{entry.name}</option>{/each}
            </select>
          </div>
        {/if}
        {#if storage}
          <div class="setting"><span>Schema version</span><strong>{storage.schemaVersion}</strong></div>
          <p class="muted">Database</p><p class="storage-path">{storage.databasePath}</p>
          <form class="workspace-form" onsubmit={(event) => { event.preventDefault(); void renameWorkspace(); }}>
            <label for="rename-workspace">Rename active workspace</label>
            <div class="workspace-fields"><input id="rename-workspace" type="text" maxlength="120" bind:value={renameName} disabled={storageLoading} required /><button type="submit" disabled={storageLoading || !renameName.trim() || renameName.trim() === storage.name}>Rename</button></div>
          </form>
          <form class="workspace-form" onsubmit={(event) => { event.preventDefault(); void createWorkspace(); }}>
            <label for="new-workspace">Create empty workspace</label>
            <div class="workspace-fields"><input id="new-workspace" type="text" maxlength="120" placeholder="e.g. Work" bind:value={newWorkspaceName} disabled={storageLoading} required /><button type="submit" class="primary" disabled={storageLoading || !newWorkspaceName.trim()}>Create</button></div>
          </form>
        {/if}
        <div class="actions"><button disabled={storageLoading} onclick={createDemo}>Create demo profile</button></div>
        <p class="muted">Creates and selects a separate workspace containing fictional examples. Existing workspaces are not changed.</p>
        {#if storage && storage.id !== personalId}
          <div class="actions"><button disabled={storageLoading} onclick={() => {archiveAction = 'archive';}}>Archive active workspace</button>{#if currentProfile?.demo}<button disabled={storageLoading} onclick={() => {archiveAction = 'reset';}}>Reset demo profile</button>{/if}</div>
          {#if archiveAction}<p class="notice">{archiveAction === 'reset' ? 'Create a fresh demo and archive the previous profile? Its data will be retained.' : 'Hide this workspace from the active list and switch to Personal? Its data will be retained.'}</p><div class="actions"><button disabled={storageLoading} onclick={changeArchive}>Confirm</button><button disabled={storageLoading} onclick={() => {archiveAction = null;}}>Cancel</button></div>{/if}
        {/if}
        <details class="settings-disclosure"><summary>Archived workspaces ({profiles.filter(entry => entry.archived).length})</summary>
          {#each profiles.filter(entry => entry.archived) as entry (entry.id)}
            <div class="setting"><span>{entry.name}{#if entry.demo}<small>Fictional demo</small>{/if}</span><div class="actions"><button disabled={storageLoading || removalTarget !== null} onclick={() => restoreProfile(entry.id)}>Restore</button><button disabled={storageLoading || removalTarget !== null} onclick={() => backupArchived(entry)}>Back up</button><button disabled={storageLoading || removalTarget !== null || entry.id === storage?.id || entry.id === personalId} onclick={() => beginRemoval(entry)}>Delete…</button></div></div>
            {#if removalTarget?.id === entry.id}
              <form class="workspace-form settings-subsection" onsubmit={(event) => { event.preventDefault(); void removeArchived(); }}>
                <p class="m4-danger">Permanently delete {entry.name}?</p>
                <p>All records, linked and unlinked local evidence files will be removed. This cannot be undone. Back up important data first. External exports and backups are not removed.</p>
                <label for="remove-workspace-name">Type the exact profile name: {entry.name}</label>
                <input id="remove-workspace-name" type="text" bind:value={removalConfirmation} disabled={storageLoading} autocomplete="off" required />
                <label class="setting"><span>I understand that this deletes the local profile and its files permanently.</span><input type="checkbox" bind:checked={removalAcknowledged} disabled={storageLoading} /></label>
                <div class="actions"><button type="submit" disabled={storageLoading || !removalAcknowledged || removalConfirmation !== entry.name}>Permanently delete</button><button type="button" disabled={storageLoading} onclick={cancelRemoval}>Cancel</button></div>
              </form>
            {/if}
          {:else}<p class="muted">No archived workspaces.</p>{/each}
          <p class="muted">Archives retain their data and files on disk until permanently deleted. The default profile cannot be deleted. Deletion is not secure disk erasure.</p>
          {#if removalResidues.length}
            <div class="notice" role="alert"><strong>Interrupted profile removal</strong><p>These paths may contain remaining data from an incomplete deletion. CertTally does not automatically erase them. Close the application and inspect them manually before removing anything.</p>{#each removalResidues as path (path)}<p class="storage-path">{path}</p>{/each}</div>
          {/if}
        </details>
        {#if storageLoading}<p class="muted" role="status">Working with local storage…</p>{/if}
        {#if storageError}<p role="alert">{storageError}</p>{/if}
        {#if storageMessage}<p class="status" role="status">{storageMessage}</p>{/if}
        <div class="actions"><button disabled={storageLoading} onclick={loadStorage}><RefreshCw size={16} />{storage ? 'Refresh workspaces' : 'Retry'}</button></div>
      </section>
      </div>
      <div class="settings-panel" role="tabpanel" id={settingsPanelId(2)} aria-labelledby={settingsTabId(2)} tabindex="0" hidden={settingsSection !== 'Categories'}>
        {#if storage}{#key storage.id}<Categories workspaceId={storage.id} />{/key}{:else}<section><h2>Categories</h2><p class="muted">Select a profile to manage categories.</p></section>{/if}
      </div>
      <div class="settings-panel" role="tabpanel" id={settingsPanelId(3)} aria-labelledby={settingsTabId(3)} tabindex="0" hidden={settingsSection !== 'Payments'}>
        {#if storage}{#key storage.id}<section id="settings-payments"><h2>Payments &amp; renewal fees</h2><Payments workspaceId={storage.id} standalone={true} /></section>{/key}{:else}<section><h2>Payments &amp; renewal fees</h2><p class="muted">Select a profile to manage payments.</p></section>{/if}
      </div>
      <div class="settings-panel" role="tabpanel" id={settingsPanelId(4)} aria-labelledby={settingsTabId(4)} tabindex="0" hidden={settingsSection !== 'Backups'}>
        {#key storage?.id}<WorkspaceBackups workspaceId={storage?.id ?? null} onRestored={loadStorage} />{/key}
      </div>
      <div class="settings-panel" role="tabpanel" id={settingsPanelId(5)} aria-labelledby={settingsTabId(5)} tabindex="0" hidden={settingsSection !== 'Templates'}><TemplateManager /></div>
      <div class="settings-panel" role="tabpanel" id={settingsPanelId(6)} aria-labelledby={settingsTabId(6)} tabindex="0" hidden={settingsSection !== 'About & updates'}>
      <section id="settings-updates"><h2>Updates</h2><label class="setting"><span>Check for updates at startup<small>Connects to GitHub in the background when enabled.</small></span><input type="checkbox" checked={startupCheck} onchange={(event) => { startupCheck = event.currentTarget.checked; savePreference('certtally.startupCheck', String(startupCheck)); }} /></label>
        <div class="actions"><button class="primary" disabled={updateBusy} onclick={checkUpdates}><RefreshCw size={16} />{checking ? 'Checking…' : 'Check for updates'}</button>{#if update?.available && update.artifact}<button disabled={updateBusy} onclick={openRelease}>Open release <ExternalLink size={15} /></button><button disabled={updateBusy} onclick={verifyUpdate}>{verifyingUpdate ? 'Verifying…' : 'Verify downloaded file'}</button><button disabled={updateBusy} onclick={downloadUpdate}>{downloadingUpdate ? 'Downloading…' : 'Download verified update'}</button>{/if}</div>
        <p class="status" role="status">{message}</p>
        {#if update?.artifact}<p class="muted">Expected file: {update.artifact.filename} · {update.artifact.size} bytes. Manifest verification alone does not verify the binary. In-app downloads are verified and staged. Installation requires a separate explicit action.</p>{/if}
        {#if installTarget && downloadedTag === update?.latest && !installedUpdate && update?.artifact?.target === 'windows-x86_64'}
          <div class="settings-subsection">
            <h3>Install Windows EXE update</h3>
            <p class="muted">The update helper will wait for CertTally to close before replacing <code>{installTarget}</code>. The current filename and a previous-version copy will be retained. Save your work and back up your profile first. Do not run CertTally as administrator to install updates.</p>
            <label class="setting"><span>I want to replace this EXE and will close CertTally normally within three minutes.</span><input type="checkbox" bind:checked={installConfirmed} disabled={updateBusy} /></label>
            <div class="actions"><button class="primary" disabled={updateBusy || !installConfirmed} onclick={installWindows}>{installingUpdate ? 'Preparing…' : 'Schedule EXE replacement'}</button></div>
          </div>
        {:else if installTarget && downloadedTag === update?.latest && !installedUpdate && update?.artifact?.target === 'linux-x86_64'}
          <div class="settings-subsection">
            <h3>Install AppImage update</h3>
            <p class="muted">The running AppImage will be replaced at <code>{installTarget}</code>, keeping its current filename and a separate copy of the previous version. The current process will remain open until you close it. Back up your profile before updating. If Gear Lever manages this AppImage, use Gear Lever instead to avoid conflicting update metadata.</p>
            <label class="setting"><span>I want to replace this AppImage and will close and reopen CertTally afterwards.</span><input type="checkbox" bind:checked={installConfirmed} disabled={updateBusy} /></label>
            <div class="actions"><button class="primary" disabled={updateBusy || !installConfirmed} onclick={installAppImage}>{installingUpdate ? 'Installing…' : 'Replace AppImage'}</button></div>
          </div>
        {:else if !installedUpdate && downloadedTag && downloadedTag === update?.latest && update?.artifact?.target === 'windows-x86_64'}
          <p class="muted">In-place installation is unavailable. Close CertTally before manually replacing the old EXE with the verified download. Keep a copy of the previous version.</p>
        {/if}
        {#if verificationMessage}<p role="status">{verificationMessage}</p>{/if}
      </section>
      <section id="settings-about"><h2>About</h2><div class="about"><img src={logo} alt="" /><div><h3>CertTally</h3><p>Version {version} · MIT</p><p>Author: Hoek</p><button class="text-button" onclick={() => openLink(repository)}>github.com/h0ek/certtally <ExternalLink size={15} /></button></div></div></section>
      </div>
    {:else if page === 'Dashboard' && storage}
      {#key storage.id}<ReportView workspaceId={storage.id} dashboard={true} showReminders={reminders} {renewalWindow} />{/key}
    {:else if page === 'Reports' && storage}
      {#key storage.id}<ReportView workspaceId={storage.id} />{/key}
    {:else if page === 'Dashboard' || page === 'Reports'}
      <section><p class="muted">Open a workspace to view reports.</p></section>
    {:else if !storage && (page === 'Activities' || page === 'Certifications')}
      <section><p class="muted">Open a workspace to manage {page.toLowerCase()}.</p></section>
    {/if}
    {#if storage}
      {#key storage.id}
        {#if page === 'Activities' || activityDraft}
          <div hidden={page !== 'Activities'}><Activities workspaceId={storage.id} onDraft={(open) => activityDraft=open} /></div>
        {/if}
        {#if page === 'Certifications' || certificationDraft}
          <div hidden={page !== 'Certifications'}><Certifications workspaceId={storage.id} onDraft={(open) => certificationDraft=open} /></div>
        {/if}
      {/key}
    {/if}
  </main>
</div>
