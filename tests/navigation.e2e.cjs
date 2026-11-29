const { chromium } = require('playwright-core');
const fs = require('node:fs/promises');
const path = require('node:path');
const assert = require('node:assert/strict');

const dir = path.resolve(process.argv[2] ?? 'dist');
const fixture = {
  personal: '00000000-0000-4000-8000-000000000001',
  extra: '00000000-0000-4000-8000-000000000002',
};
const root = process.argv[3];

async function run() {
  const browser = await chromium.launch({
    executablePath: process.env.CHROMIUM_EXECUTABLE,
    headless: true, args: ['--disable-background-networking'],
  });
  const ctx = await browser.newContext({ viewport: {width: 640, height: 480}, colorScheme: 'light', serviceWorkers: 'block' });
  await ctx.route('**/*', async route => {
    const requested = new URL(route.request().url());
    if (requested.hostname !== 'certtally.test') return route.abort();
    const file = path.join(dir, requested.pathname === '/' ? 'index.html' : requested.pathname);
    const contentTypes = {'.html':'text/html', '.js':'text/javascript', '.css':'text/css', '.png':'image/png'};
    return route.fulfill({status: 200, body: await fs.readFile(file), contentType: contentTypes[path.extname(file)]});
  });
  await ctx.addInitScript(({personal, extra}) => {
    const calls = [];
    window.auditInvokes = calls;
    const fixtureProfiles = [
      {id: personal, name:'Personal', archived:false, demo:false},
      {id: extra, name:'Synthetic Work', archived:false, demo:false},
    ];
    window.__TAURI_INTERNALS__ = {
      async invoke(command, args = {}) {
        calls.push({command, args});
        switch (command) {
          case 'plugin:app|version': return '1.0.0-alpha.1';
          case 'workspace_profiles': return localStorage.auditBroken === 'all' ? fixtureProfiles.map(f=>({...f,error:'Synthetic unreadable database'})) : fixtureProfiles;
          case 'workspace_removal_residues': return [];
          case 'storage_info': {
            if (localStorage.auditBroken === 'true') throw Error('Synthetic storage error');
            return {...fixtureProfiles.find(x => x.id === args.id), schemaVersion:12, databasePath:'/synthetic/test.db'};
          }
          case 'report_snapshot': case 'report_filtered': return {
            workspace:'Personal', as_of:args.asOf, year:args.year, tables:[
              {name:'Overview', columns:['Metric','Count'], rows:[['Active certifications','0']]},
              {name:'Synthetic wide table', columns:Array.from({length:14}, (_,i) => 'Column '+i), rows:[Array.from({length:14}, () => 'Synthetic cell content')]},
            ],
          };
          case 'check_update': return {available:true, latest:'1.0.0', artifact:{target:'linux-x86_64', filename:'synthetic.AppImage', size:123, sha256:'test'}};
          case 'certification_list': case 'activity_list': case 'certification_categories':
          case 'certification_templates': case 'activity_templates': case 'fee_list': case 'template_list':
            return [];
          default: throw Error('Unexpected fixture command '+command);
        }
      },
    };
  }, fixture);
  const p = await ctx.newPage();
  p.setDefaultTimeout(8000);
  const errors = [];
  p.on('pageerror', error => errors.push(error.message));
  const log = (caseName, data) => console.log(caseName, JSON.stringify(data));
  const nav = name => p.getByRole('navigation', {name:'Main navigation'}).getByRole('button', {name, exact:true});
  const h1 = p.getByRole('heading', {level:1});
  const tab = name => p.getByRole('tab', {name, exact:true});
  const focus = () => p.evaluate(() => ({tag:document.activeElement.tagName, text:document.activeElement.textContent.trim(), id:document.activeElement.id, outline:getComputedStyle(document.activeElement).outlineStyle}));
  const width = () => p.evaluate(() => ({screen:innerWidth, doc:document.documentElement.scrollWidth}));
  try {
    await p.goto('http://certtally.test/');
    await p.getByText('Profile: Personal', {exact:true}).waitFor();
    await p.keyboard.press('Tab');
    assert.match((await focus()).text, /Skip to content/);
    await p.keyboard.press('Enter');
    assert.equal((await focus()).id, 'main-content');
    log('keyboard_skip', await focus().then(({id,tag,outline}) => ({id,tag,outline})));
    for (const name of ['Certifications','Activities','Reports','Settings','Dashboard']) {
      await nav(name).click();
      assert.equal(await h1.innerText(), name);
      assert.equal(await nav(name).getAttribute('aria-current'), 'page');
      const selected = await focus();
      assert.equal(selected.tag, 'H1');
      assert.equal(selected.outline, 'none');
      log('pointer_page', {name,...selected,...await width()});
    }
    await nav('Settings').focus();
    await p.keyboard.press('Enter');
    assert.equal((await focus()).outline, 'solid');
    await p.keyboard.press('Tab');
    assert.equal((await focus()).text, 'General');
    await p.keyboard.press('ArrowLeft');
    assert.equal((await focus()).text, 'About & updates');
    await p.keyboard.press('Home');
    assert.equal((await focus()).text, 'General');
    await p.keyboard.press('End');
    assert.equal(await p.getByRole('tabpanel').count(), 1);
    await p.keyboard.press('Tab');
    assert.equal((await focus()).id, 'settings-panel-6');
    log('keyboard_settings', {visiblePanels:await p.getByRole('tabpanel').count(), ...await focus().then(({id,outline}) => ({id,outline}))});
    assert.equal(await p.getByRole('checkbox', {name:/Check for updates at startup/}).isChecked(), false);
    assert.equal(await p.evaluate(() => window.auditInvokes.some(x => x.command === 'check_update')), false);
    await tab('General').click();
    await p.getByLabel('Theme', {exact:true}).selectOption('dark');
    assert.equal(await p.locator('html').getAttribute('data-theme'), 'dark');
    await p.reload();
    await p.getByText('Profile: Personal', {exact:true}).waitFor();
    assert.equal(await p.locator('html').getAttribute('data-theme'), 'dark');
    if (root) await p.screenshot({path:path.join(root,'dashboard-dark.png')});
    log('theme_reload', {theme:await p.locator('html').getAttribute('data-theme')});
    await nav('Settings').click();
    await tab('Profiles').click();
    await p.getByLabel('Active workspace', {exact:true}).selectOption(fixture.extra);
    await p.getByText('Profile: Synthetic Work', {exact:true}).waitFor();
    await p.getByLabel('Create empty workspace').fill('Temporary draft');
    await tab('General').click();
    assert.equal(await p.getByLabel('Create empty workspace').isVisible(), false);
    await tab('Profiles').click();
    assert.equal(await p.getByLabel('Create empty workspace').inputValue(), 'Temporary draft');
    await p.reload();
    await p.getByText('Profile: Synthetic Work', {exact:true}).waitFor();
    log('profile_selection_reload', {workspace:'Synthetic Work', nearbyTabDraftRetained:true});
    await nav('Activities').click();
    await p.getByRole('button', {name:'Add activity', exact:true}).click();
    await p.getByLabel('Name', {exact:true}).fill('Synthetic unsaved learning');
    assert.equal(await p.getByLabel('Name', {exact:true}).inputValue(), 'Synthetic unsaved learning');
    const dialogs = [];
    p.on('dialog', async d => {dialogs.push(d.message()); await d.dismiss();});
    await nav('Reports').click();
    await nav('Activities').click();
    const titleAfter = await p.getByLabel('Name', {exact:true}).inputValue();
    assert.equal(titleAfter, 'Synthetic unsaved learning');
    assert.deepEqual(dialogs, []);
    log('unsaved_activity_retained', {titleAfter});
    await p.getByRole('button',{name:'Cancel',exact:true}).click();
    await nav('Reports').click();
    const wide = p.locator('.report-table-wrap').last();
    await wide.waitFor();
    const region = await wide.evaluate(el => ({client:el.clientWidth, scroll:el.scrollWidth, tabIndex:el.tabIndex}));
    log('responsive_report_table', {region,...await width()});
    assert.ok(region.scroll > region.client);
    assert.equal(region.tabIndex, 0);
    assert.equal((await width()).doc, 640);
    if (root) await p.screenshot({path:path.join(root,'report-dark-narrow.png'), fullPage:true});
    await nav('Settings').click();
    await tab('About & updates').click();
    await p.getByRole('button', {name:'Check for updates', exact:true}).click();
    await p.getByText('Version 1.0.0 has a verified release manifest.', {exact:true}).waitFor();
    await nav('Dashboard').click();
    await p.getByRole('button', {name:'View update', exact:true}).click();
    assert.equal((await focus()).outline, 'none');
    assert.equal(await tab('About & updates').getAttribute('aria-selected'), 'true');
    await p.evaluate(() => localStorage.auditBroken = 'true');
    await p.reload();
    await p.getByRole('button', {name:'View details', exact:true}).focus();
    await p.keyboard.press('Space');
    assert.equal((await focus()).outline, 'solid');
    assert.equal(await tab('Profiles').getAttribute('aria-selected'), 'true');
    log('notice_activation', {mockUpdatePointer:'no outline, About & updates', mockStorageKeyboard:'solid outline, Profiles'});
    await p.evaluate(() => localStorage.auditBroken = 'all');
    await p.reload();
    await nav('Settings').click();
    await tab('Backups').click();
    assert.equal(await p.getByRole('button',{name:'Restore backup',exact:true}).isEnabled(),true);
    assert.equal(await p.getByRole('button',{name:'Create backup',exact:true}).isDisabled(),true);
    log('restore_available_without_profile', true);
    assert.deepEqual(errors, []);
    log('runtime_errors', errors);
  } finally {
    await browser.close();
  }
}

run().catch(e => {console.error(e); process.exitCode = 1;});
