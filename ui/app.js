const { invoke } = window.__TAURI__.core;
const $ = (id) => document.getElementById(id);
const pad = (n) => String(n).padStart(2, '0');
const time = (unix) => new Date(unix * 1000).toLocaleTimeString('en-GB', { hour: '2-digit', minute: '2-digit' });
const duration = (s) => s < 60 ? `${s}s` : s < 3600 ? `${Math.floor(s / 60)}m` : `${Math.floor(s / 3600)}h ${Math.floor(s / 60) % 60}m`;
let settings = null, session = null, logKey = '';

function save(change) {
  Object.assign(settings, change);
  drawSettings();
  return invoke('save_settings', { settings });
}

function drawSettings() {
  for (const el of document.querySelectorAll('[data-set]')) {
    if (el.type === 'checkbox') el.checked = settings[el.dataset.set];
    else el.value = settings[el.dataset.set];
  }
  document.querySelector(`[name=action][value="${settings.action}"]`)?.click();
  $('minutesText').textContent = settings.minutes === 1 ? 'minute' : `${settings.minutes} minutes`;
  document.body.classList.toggle('compact', settings.compact);
  const blocks = $('blocks');
  if (blocks.childElementCount !== settings.minutes) blocks.replaceChildren(...Array.from({ length: settings.minutes }, () => document.createElement('span')));
}

function draw(v) {
  if (!settings) { settings = v.settings; drawSettings(); }
  const total = settings.minutes * 60000, left = Math.min(v.remaining_ms, total), done = v.on ? 1 - left / total : 0;
  const seconds = Math.ceil((v.on ? left : total) / 1000);
  $('clock').textContent = `${pad(Math.floor(seconds / 60))}:${pad(seconds % 60)}`;
  $('status').textContent = v.status;
  $('power').setAttribute('aria-checked', v.on);
  document.body.classList.toggle('day', v.on && !settings.always_night);
  document.body.classList.toggle('walking', v.on);
  document.body.classList.toggle('asleep', !v.on);
  $('guy').style.left = `${10 + done * (innerWidth - 60)}px`;
  [...$('blocks').children].forEach((b, i) => b.classList.toggle('done', v.on && (i + 1) / settings.minutes <= done));
  if (session !== null && v.session > session) {
    $('guy').classList.remove('jump'); void $('guy').offsetWidth; $('guy').classList.add('jump');
  }
  session = v.session;
  $('session').textContent = `${v.session}×`;
  $('total').textContent = `${v.settings.total}×`;
  $('uptime').textContent = v.on ? duration(v.on_seconds) : 'Off';
  $('server').textContent = !v.games ? 'Roblox is not open'
    : v.joined ? `In this server since ${time(v.joined)}, ${duration(Math.max(0, Math.floor(Date.now() / 1000) - v.joined))}`
    : 'Roblox is open, you are not in a server';
  if (v.games > 1) $('server').textContent += ` (${v.games} windows open)`;
  const key = JSON.stringify(v.log);
  if (key !== logKey) {
    logKey = key;
    $('entries').replaceChildren(...v.log.map((e) => {
      const li = document.createElement('li'), t = document.createElement('time');
      t.textContent = time(e.time); li.append(t, e.text); return li;
    }));
  }
}

const refresh = () => invoke('view').then(draw);
for (const el of document.querySelectorAll('[data-set]')) {
  el.addEventListener('change', () => save({ [el.dataset.set]: el.type === 'checkbox' ? el.checked : Number(el.value) }));
}
$('minutes').addEventListener('input', () => { const n = Number($('minutes').value); $('minutesText').textContent = n === 1 ? 'minute' : `${n} minutes`; });
for (const el of document.querySelectorAll('[name=action]')) el.addEventListener('change', () => { if (el.value !== settings.action) save({ action: el.value }); });
$('power').onclick = () => invoke('toggle').then(refresh);
$('now').onclick = () => invoke('move_now');
$('compact').onclick = () => save({ compact: !settings.compact });
$('min').onclick = () => invoke('minimize');
$('close').onclick = () => invoke('close');
for (const tab of document.querySelectorAll('[role=tab]')) tab.onclick = () => {
  for (const t of document.querySelectorAll('[role=tab]')) t.setAttribute('aria-selected', t === tab);
  for (const s of document.querySelectorAll('main > section')) s.hidden = s.id !== tab.dataset.tab;
};
refresh();
setInterval(refresh, 500);
