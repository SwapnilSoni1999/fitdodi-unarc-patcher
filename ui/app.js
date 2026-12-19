'use strict';
const $ = id => document.getElementById(id);
const { invoke } = window.__TAURI__.core;
const drop = $('drop');
const scan = $('scan');
let activePath = '';
let scanPath = '';
let scanning = false;
const about = $('about');
let selection = null;
let busy = false;
let picking = false;
let cpus = 0;
let count = 0;

function notice(message = '') {
  $('alert').hidden = !message;
  $('alert').textContent = message;
}

function zone(state, title, text, icon = 'file') {
  drop.dataset.state = state;
  $('graphic').hidden = state !== 'empty';
  $('badge').hidden = state === 'empty';
  $('status-icon').setAttribute('href', '#' + icon);
  $('zone-title').textContent = title;
  $('detail').textContent = text;
  const done = state === 'done';
  $('choose-label').textContent = done ? 'Choose another file' : state === 'verified' ? 'Change file' : 'Browse files';
  $('choose').disabled = busy;
  $('choose').hidden = state === 'busy';
  $('action').disabled = !selection || busy;
  $('action-label').textContent = done ? 'Show in folder' : 'Create patched copy';
  $('action-icon').setAttribute('href', done ? '#folder' : '#arrow');
  $('output-label').textContent = done ? 'Verified output' : 'Output file';
  const folder = selection?.output.slice(0, selection.output.lastIndexOf('\\'));
  $('dest').textContent = folder || 'Saved beside the original installer';
  $('dest').title = folder || '';
  $('result-hash').hidden = !done;
  $('source-info').hidden = !selection;
  $('source-hash').textContent = selection?.source_hash || '';
  $('copy-hash').textContent = done ? selection.hash : '';
}

function fail(err) {
  selection = null;
  busy = false;
  zone('error', 'Cannot use this file', String(err), 'warn');
}

function show(info) {
  selection = info;
  busy = false;
  if (info.ready) {
    zone('done', info.created ? 'Patched copy created' : 'Patched copy already exists', info.output, 'tick');
    $('title').textContent = 'Your copy is ready';
    $('intro').textContent = 'The output passed verification. Your original installer is unchanged.';
  } else {
    zone('verified', 'Compatible installer found', info.source, 'tick');
    $('intro').textContent = info.format + '  ·  AFR worker setting available';
  }
}

const defaultTitle = $('title').textContent;
const defaultIntro = $('intro').textContent;
function reset() {
  $('title').textContent = defaultTitle;
  $('intro').textContent = defaultIntro;
  notice();
}

async function select(path) {
  if (busy || !path) return;
  activePath = path;
  reset();
  selection = null;
  busy = true;
  zone('busy', 'Checking the installer…', 'Reading the file table and checking AFR compatibility.');
  try { show(await invoke('inspect', { path })); }
  catch (error) { fail(error); }
}

$('choose').addEventListener('click', async () => {
  if (busy || picking) return;
  picking = true;
  try { await select(await invoke('choose')); }
  catch (err) { notice(String(err)); }
  finally { picking = false; }
});

$('action').addEventListener('click', async () => {
  if (!selection || busy) return;
  const path = selection.source;
  notice();
  if (selection.ready) {
    try { await invoke('show_copy', { path }); }
    catch (err) { notice(String(err)); }
    return;
  }
  busy = true;
  zone('busy', 'Creating a copy…', 'Updating the AFR settings and verifying the result.');
  try { show(await invoke('create_copy', { path, sourceHash: selection.source_hash })); }
  catch (err) { fail(err); }
});

window.addEventListener('paste', event => {
  if (busy || picking || about.open || scan.open) return;
  const path = event.clipboardData?.getData('text/plain').trim().replace(/^"(.*)"$/, '$1');
  if (path) select(path);
});

$('help').onclick = () => about.showModal();
$('close').onclick = () => about.close();
about.addEventListener('click', e => {
  const r = about.getBoundingClientRect();
  if (e.target === about && (e.clientX < r.left || e.clientX > r.right ||
      e.clientY < r.top || e.clientY > r.bottom)) about.close();
});
for (const [id, textId] of [['copy-source', 'source-hash'], ['copy-result','copy-hash']]) {
  const button = $(id);
  button.onclick = async () => {
    const label = button.querySelector('span');
    try {
      await navigator.clipboard.writeText($(textId).textContent);
      label.textContent = 'Copied';
    } catch {
      const range = document.createRange();
      range.selectNodeContents($(textId));
      const s = window.getSelection();
      s.removeAllRanges();
      s.addRange(range);
      label.textContent = 'Press Ctrl+C';
    }
    setTimeout(() => label.textContent = 'Copy', 1800);
  };
}

async function init() {
  [cpus, count] = await invoke('machine');
  $('cpu').textContent = cpus + ' logical processor' + (cpus === 1 ? '' : 's') + ' detected';
  $('workers').textContent = count + (count === 1 ? ' worker' : ' workers');
  await window.__TAURI__.event.listen('scan-progress', ({payload}) => {
    if(!scanning) return;
    const pct = Math.min(100, Math.floor(payload.current * 100 / Math.max(1, payload.total)));
    $('progress').value = pct;
    $('progress-text').textContent = pct + '%  ·  ' + payload.name;
  });
  const view = window.__TAURI__.webview.getCurrentWebview();
  await view.onDragDropEvent(({payload}) => {
    if (busy || picking || about.open || scan.open) { drop.classList.remove('drag'); return; }
    drop.classList.toggle('drag', ['enter','over'].includes(payload.type));
    if (payload.type !== 'drop') return;
    if (payload.paths.length === 1) select(payload.paths[0]);
    else { reset(); fail('Drop one Setup.exe at a time.'); }
  });
}
init().catch(err => notice('Drag and drop is unavailable. Use Browse files. ' + String(err)));

function scanFile(path) {
  scanPath = path || '';
  $('scan-go').textContent = 'Start check';
  $('scan-location').textContent = scanPath.slice(0,scanPath.lastIndexOf('\\')) || 'Choose Setup.exe in the folder with your repack files.';
  $('scan-go').disabled = !scanPath;
  $('scan-result').textContent = '';
}
$('archives').onclick = () => {
  if (busy || picking) return;
  scanFile(activePath);
  scan.showModal();
};
$('dismiss').onclick = () => scan.close();
scan.addEventListener('cancel', e => { if(scanning) e.preventDefault(); });
$('scan-pick').onclick = async () => {
  if (scanning || picking) return;
  picking = true;
  try {
    const path = await invoke('choose');
    if (path) scanFile(path);
  } catch(err) { $('scan-result').textContent = String(err); }
  finally { picking = false; }
};
$('scan-go').onclick = async () => {
  const button = $('scan-go');
  if (scanning) { button.disabled = true; await invoke('stop_scan'); return; }
  if (!scanPath || picking) return;
  const msg = $('scan-result');
  msg.textContent = '';
  msg.className = '';
  scanning = true;
  $('progress').value = 0;
  $('progress-text').textContent = 'Looking for a checksum list…';
  $('progress').hidden = $('progress-text').hidden = false;
  $('dismiss').disabled = $('scan-pick').disabled = true;
  button.textContent = 'Stop check';
  try {
    const r = await invoke('check_archives',{path:scanPath});
    const lines = [r.matched + ' of ' + r.checked + ' checked files match.'];
    for (const [label,items] of [['Mismatch',r.changed],['Missing',r.missing],['Unreadable',r.unreadable]]) {
      if (items.length) lines.push(label + ' (' + items.length + ')  ·  ' + items.slice(0,5).join(', ') + (items.length>5 ? ' …' : ''));
    }
    if (r.missing.length) lines.push('Some missing files may be optional languages or videos.');
    if (r.unlisted) lines.push('Archives outside this list (' + r.unlisted + ') were skipped.');
    msg.textContent = lines.join('\n');
    msg.className = lines.length === 1 ? 'success' : 'warn';
  } catch(err) { msg.textContent=String(err); }
  finally {
    scanning = false;
    $('progress').hidden = $('progress-text').hidden = true;
    $('dismiss').disabled = $('scan-pick').disabled = button.disabled = false;
    button.textContent = 'Check again';
  }
};
