'use strict';

const $ = (s, root = document) => root.querySelector(s);
const $$ = (s, root = document) => [...root.querySelectorAll(s)];
const esc = s => String(s).replace(/[&<>"']/g, c => `&#${c.charCodeAt(0)};`);
const STORAGE_KEY = 'capsicum-cultivation';

let started = false, catalog, symptomLabels = {}, last = null, plantViewer = null, labViewer = null;

async function api(path, body) {
  let res;
  try {
    res = await fetch(path, body && { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) });
  } catch (_) {
    throw new Error('Brak połączenia z serwerem. Sprawdź, czy capsicum-serve działa.');
  }
  const text = await res.text();
  let data;
  try { data = JSON.parse(text); } catch (_) { throw new Error(text || `Błąd serwera (${res.status})`); }
  if (!res.ok) throw new Error(data.error || `Błąd serwera (${res.status})`);
  return data;
}

// ── Tabs ────────────────────────────────────────────────────────────────────
$$('nav button').forEach(b => b.addEventListener('click', () => {
  $$('nav button').forEach(x => x.setAttribute('aria-selected', x === b));
  $$('main').forEach(m => { m.hidden = m.id !== `tab-${b.dataset.tab}`; });
}));

// ── Cultivation form ────────────────────────────────────────────────────────
const LIGHT_DEFAULTS = {
  sun: { hours: 8, month: new Date().getMonth() + 1, latitude: 52, place: 'outdoor' },
  lamp: { ppfd: 400, hours: 14 },
  lux: { lux: 20000, hours: 12, source: 'sun' },
  dli: { dli: 25 },
};
const COMPOSITION = [['n_no3', 'N azotanowy, %'], ['n_nh4', 'N amonowy, %'], ['n_urea', 'N mocznik/organiczny, %'], ['p2o5', 'P₂O₅, %'], ['k2o', 'K₂O, %'],
  ['cao', 'CaO, %'], ['mgo', 'MgO, %'], ['fe', 'Fe, %'], ['density', 'Gęstość (płynny), g/ml']];

const lightMode = () => $('[data-path="light.mode"]').value;

/** Fields in use: those of other light modes share paths and must be skipped */
const fields = () => $$('#crop-form [data-path]').filter(f => {
  const light = f.closest('[data-light]');
  return !light || light.dataset.light === lightMode();
});

function syncVisibility() {
  $$('[data-light]').forEach(e => { e.hidden = e.dataset.light !== lightMode(); });
  $$('[data-fixed]').forEach(e => { e.hidden = $('#when-dry').checked; });
}

function fillLight(light) {
  $('[data-path="light.mode"]').value = light.mode;
  for (const [k, v] of Object.entries(light)) {
    const f = $(`[data-light="${light.mode}"] [data-path="light.${k}"]`);
    if (f) f.value = v;
  }
}

function fill(c) {
  fillLight(c.light);
  for (const f of $$('#crop-form [data-path]')) {
    const [a, b] = f.dataset.path.split('.');
    if (a === 'light') continue;
    const v = b ? c[a][b] : c[a];
    if (f.type === 'checkbox') f.checked = v; else f.value = v ?? '';
  }
  $('#fertilizers').innerHTML = '';
  c.fertilizers.forEach(addFertilizer);
  $$('#symptoms input').forEach(i => { i.checked = c.observed.includes(i.value); });
  syncVisibility();
}

function number(input, label) {
  input.classList.remove('invalid');
  if (input.value === '' && input.dataset.optional !== undefined && !input.validity.badInput) return null;
  const v = input.valueAsNumber;
  if (Number.isNaN(v)) {
    input.classList.add('invalid');
    const box = input.closest('details');
    if (box) box.open = true;
    input.focus();
    throw new Error(`Wpisz liczbę w polu „${label.trim()}”.`);
  }
  return v;
}

const labelOf = f => [...f.closest('label').childNodes].filter(n => n.nodeType === 3).map(n => n.textContent).join('');

function read() {
  const c = { light: {}, climate: {}, medium: {}, water: {}, irrigation: {}, plant: {} };
  for (const f of fields()) {
    const [a, b] = f.dataset.path.split('.');
    const v = f.type === 'checkbox' ? f.checked : f.type === 'number' ? number(f, labelOf(f)) : f.dataset.number !== undefined ? Number(f.value) : f.value;
    if (b) c[a][b] = v; else c[a] = v;
  }
  c.fertilizers = $$('.fertilizer').map(row => {
    const f = { name: $('[data-f="name"]', row).value };
    for (const i of $$('input[type="number"]', row)) f[i.dataset.f] = number(i, `${f.name}: ${labelOf(i)}`);
    f.fe_form = $('[data-f="fe_form"]', row).value;
    f.per_litre = $('[data-f="per_litre"]', row).value === 'true';
    f.sulfate = $('[data-f="sulfate"]', row).checked;
    return f;
  });
  c.observed = $$('#symptoms input:checked').map(i => i.value);
  return c;
}

function addFertilizer(f) {
  const row = document.createElement('div');
  row.className = 'fertilizer';
  const num = (k, label, step = 'any') => `<label>${label} <input type="number" data-f="${k}" min="0" step="${step}" value="${f[k]}"></label>`;
  row.innerHTML = `
    <div class="fertilizer-head"><input type="text" data-f="name" aria-label="Nazwa nawozu" value="${esc(f.name)}"><button type="button" class="remove" title="Usuń nawóz">Usuń</button></div>
    <div class="grid3">
      ${num('dose', 'Dawka, g lub ml')}
      <label>Podawana <select data-f="per_litre"><option value="true">na litr</option><option value="false">na roślinę</option></select></label>
      <label><span class="every"></span> <input type="number" data-f="every" min="1" step="1" value="${f.every}"></label>
    </div>
    <details><summary>Skład z etykiety</summary><div class="grid3">
      ${COMPOSITION.map(([k, l]) => num(k, l)).join('')}
      <label>Forma żelaza <select data-f="fe_form"><option value="salt">sól / brak</option><option value="edta">EDTA</option><option value="dtpa">DTPA</option><option value="eddha">EDDHA</option></select></label>
      ${num('release_days', 'Uwalnianie przez, dni', '1')}
      <label class="check"><input type="checkbox" data-f="sulfate" ${f.sulfate ? 'checked' : ''}> Zawiera siarczany</label>
    </div></details>`;
  $('[data-f="per_litre"]', row).value = String(f.per_litre);
  $('[data-f="fe_form"]', row).value = f.fe_form;
  const unit = () => { $('.every', row).textContent = $('[data-f="per_litre"]', row).value === 'true' ? 'Co które podlewanie' : 'Co ile dni'; };
  $('[data-f="per_litre"]', row).addEventListener('change', unit);
  $('.remove', row).addEventListener('click', () => { row.remove(); changed(); });
  unit();
  $('#fertilizers').appendChild(row);
}

/** Input edited: remember it and show that the report is out of date */
function changed() {
  $('#results').classList.toggle('stale', last !== null);
  try { localStorage.setItem(STORAGE_KEY, JSON.stringify(read())); } catch (_) { /* incomplete input or no storage */ }
}

$('#crop-form').addEventListener('change', e => {
  if (e.target.id === 'add-fertilizer' && e.target.value !== '') {
    addFertilizer(catalog.fertilizers[Number(e.target.value)]);
    e.target.value = '';
  }
  if (e.target.dataset.path === 'light.mode') fillLight({ mode: lightMode(), ...LIGHT_DEFAULTS[lightMode()] });
  syncVisibility();
  if (e.target.id !== 'dh' && e.target.type !== 'file') changed();
});

$('#dh-apply').addEventListener('click', () => {
  const dh = $('#dh').valueAsNumber;
  if (!(dh >= 0)) return $('#dh').focus();
  // 1 °dH = 0.357 meq/l; typical tap water: 80% of it calcium, the rest magnesium
  $('[data-path="water.ca"]').value = Math.round(dh / 2.8 * 0.8 * 20.04);
  $('[data-path="water.mg"]').value = Math.round(dh / 2.8 * 0.2 * 12.15);
  $('[data-path="water.hco3"]').value = '';
  changed();
});

$('#save').addEventListener('click', () => {
  try {
    const a = document.createElement('a');
    a.href = URL.createObjectURL(new Blob([JSON.stringify(read(), null, 2)], { type: 'application/json' }));
    a.download = 'uprawa.json';
    a.click();
    URL.revokeObjectURL(a.href);
  } catch (e) { $('#form-error').textContent = e.message; }
});
$('#load').addEventListener('click', () => $('#file').click());
$('#file').addEventListener('change', async e => {
  const file = e.target.files[0];
  e.target.value = '';
  if (!file) return;
  try {
    fill(withDefaults(JSON.parse(await file.text())));
    $('#form-error').textContent = '';
    changed();
  } catch (_) { $('#form-error').textContent = 'To nie jest plik z danymi uprawy zapisany w tym programie.'; }
});
$('#reset').addEventListener('click', () => { fill(catalog.defaults); changed(); });

function withDefaults(c) {
  const d = catalog.defaults, out = { ...d, ...c };
  for (const k of ['climate', 'medium', 'water', 'irrigation', 'plant']) out[k] = { ...d[k], ...c[k] };
  const blank = Object.fromEntries(Object.keys(d.fertilizers[0]).map(k => [k, 0]));
  out.fertilizers = out.fertilizers.map(f => ({ ...blank, name: '', fe_form: 'salt', sulfate: false, per_litre: true, density: 1, dose: 1, every: 1, ...f }));
  return out;
}

// ── Diagnosis ───────────────────────────────────────────────────────────────
$('#crop-form').addEventListener('submit', async e => {
  e.preventDefault();
  $('#form-error').textContent = '';
  $('#run').disabled = true;
  try {
    const input = read();
    last = { ...await api('/api/diagnose', input), input };
    showReport(last);
    // One-column layout: the report is far below the button
    if (started && innerWidth <= 860) $('#results').scrollIntoView({ behavior: 'smooth' });
    started = true;
  } catch (err) { $('#form-error').textContent = err.message; }
  $('#run').disabled = false;
});

const LEVEL = { critical: 'poważne', warning: 'uwaga', info: 'informacja' };
const AGREEMENT = { confirmed: 'zgodne z symulacją', unexplained: 'model tego nie tłumaczy', not_seen: 'model przewiduje, nie zgłaszasz' };

function showReport(r) {
  $('#results').classList.remove('stale');
  const end = r.result.days[r.result.days.length - 1];
  const stat = (k, v) => `<div><dt>${k}</dt><dd>${v}</dd></div>`;
  let html = `<div class="panel"><p class="verdict">${esc(r.verdict)}</p><dl class="stats">
    ${stat('Światło (DLI)', `${fmt(r.result.dli, 0)} mol/m²`)}${stat('pH podłoża na końcu', fmt(end.ph))}${stat('EC w strefie korzeni', `${fmt(end.ec)} mS/cm`)}
    ${stat('Zdrowy plon', `${fmt(r.now.healthy_yield_g, 0)} g`)}${stat('Zasadowość wody', `${fmt(r.water_alkalinity_meq)} meq/l`)}</dl></div>`;

  if (r.comparison.length) {
    html += `<div class="panel"><h2>Symulacja a Twoja roślina${r.agreement === null ? '' : `: zgodność ${fmt(r.agreement * 100, 0)}%`}</h2>
      ${r.comparison.map(c => `<div class="issue"><div class="issue-head"><h3>${esc(c.label)}</h3><span class="tag ${c.agreement}">${AGREEMENT[c.agreement]}</span></div><p>${esc(c.note)}</p></div>`).join('')}</div>`;
  }
  if (r.predicted.length) {
    html += `<div class="panel"><h2>Co powinno być widać na roślinie</h2><div class="scroll"><table><tr><th>Objaw</th><th class="n">Nasilenie</th><th>Skąd się bierze</th></tr>
      ${r.predicted.map(p => `<tr><td>${esc(p.label)}</td><td class="n">${fmt(Math.min(p.strength, 1) * 100, 0)}%</td><td>${esc(p.cause)}</td></tr>`).join('')}</table></div>
      ${r.overlap ? `<p>${esc(r.overlap)}</p>` : ''}
      ${r.comparison.length ? '' : '<p class="hint">Zaznacz w formularzu, co naprawdę widzisz, i uruchom ponownie. Dostaniesz porównanie.</p>'}</div>`;
  }
  if (r.issues.length) {
    html += `<div class="panel"><h2>Problemy i co z nimi zrobić</h2>${r.issues.map(i => `<div class="issue">
      <div class="issue-head"><h3>${esc(i.title)}</h3><span class="tag ${i.level}">${LEVEL[i.level]}${i.from_day ? `, od dnia ${i.from_day}` : ''}</span></div>
      <ul>${i.evidence.map(e => `<li>${esc(e)}</li>`).join('')}</ul><p>${esc(i.action)}</p></div>`).join('')}</div>`;
  }
  const row = (name, o) => `<tr><td>${esc(name)}</td><td class="n">${fmt(o.healthy_yield_g, 0)} g</td><td class="n">${fmt(o.biomass_g, 0)} g</td><td class="n">${fmt(o.ber_share * 100, 0)}%</td></tr>`;
  if (r.improvements.length || r.plan.length) {
    html += `<div class="panel"><h2>Co by było, gdyby…</h2><div class="scroll"><table><tr><th>Zmiana</th><th class="n">Zdrowy plon</th><th class="n">Sucha masa</th><th class="n">Sucha zgnilizna</th></tr>
      ${row('Tak jak teraz', r.now)}${r.improvements.map(i => row(i.change, i.after)).join('')}
      ${r.plan.length > 1 ? row(`Razem: ${r.plan.join(' + ')}`, r.after_plan) : ''}</table></div></div>`;
  }
  if (r.solutions.length) {
    html += `<div class="panel"><h2>Gotowy roztwór, mg/l</h2><div class="scroll"><table><tr><th>Nawóz</th>${['N', 'P', 'K', 'Ca', 'Mg', 'Fe'].map(x => `<th class="n">${x}</th>`).join('')}</tr>
      ${r.solutions.map(s => `<tr><td>${esc(s.name)}</td>${s.ppm.map(x => `<td class="n">${fmt(x, x < 10 ? 1 : 0)}</td>`).join('')}</tr>`).join('')}</table></div></div>`;
  }
  $('#report').innerHTML = html;
  $('#assumptions').hidden = false;
  $('#assumptions').innerHTML = `<h2>Czego model nie wie i co założył</h2><ul>${r.assumptions.map(a => `<li>${esc(a)}</li>`).join('')}</ul>`;
  showCharts(r.result.days);
  showPlant(r.snapshots);
}

const NUTRIENTS = ['Azot (N)', 'Fosfor (P)', 'Potas (K)', 'Wapń (Ca)', 'Magnez (Mg)', 'Żelazo (Fe)'];

function showCharts(days) {
  $('#charts-panel').hidden = false;
  const box = $('#charts');
  box.innerHTML = '';
  const series = f => days.map(d => [d.day, f(d)]);
  const max = f => Math.max(...days.map(f));
  lineChart(box, series(d => d.ph), { title: 'pH podłoża', band: [5.5, 6.8], note: 'pas: zakres dobry dla papryki' });
  lineChart(box, series(d => d.ec), { title: 'EC przy korzeniach', unit: 'mS/cm', min: 0, note: 'stężenie soli w roztworze' });
  lineChart(box, series(d => d.water * 100), { title: 'Dostępna woda', unit: '%', min: 0, max: Math.max(100, max(d => d.water * 100)), digits: 0, note: 'powyżej 100%: podłoże zalane' });
  lineChart(box, series(d => d.roots.live_g), { title: 'Żywe korzenie', unit: 'g', min: 0, note: 'sucha masa' });
  lineChart(box, series(d => d.roots.oxygen_min), { title: 'Tlen w najgorszej warstwie', unit: 'kPa', min: 0, max: 21, limit: { value: 2 }, note: 'poniżej 2 korzenie obumierają, w powietrzu jest 21' });
  lineChart(box, series(d => d.leaf_area_m2), { title: 'Powierzchnia liści', unit: 'm²', min: 0, digits: 2 });
  lineChart(box, series(d => d.fruit_fresh_g), { title: 'Świeża masa owoców', unit: 'g', min: 0, digits: 0 });
  lineChart(box, series(d => d.ber_risk * 100), { title: 'Ryzyko suchej zgnilizny', unit: '%', min: 0, max: 100, digits: 0, note: 'dla owoców zawiązanych danego dnia' });
  NUTRIENTS.forEach((name, i) => lineChart(box, series(d => d.tissue[i] / catalog.critical[i] * 100), {
    title: `${name} w liściach`, unit: '%', min: 0, digits: 0, limit: { value: 100 }, note: 'linia 100%: poniżej zaczyna się niedobór',
  }));
  const cols = [['Dzień', d => d.day], ['pH', d => fmt(d.ph)], ['EC', d => fmt(d.ec)], ['Woda, %', d => fmt(d.water * 100, 0)], ['Liście, m²', d => fmt(d.leaf_area_m2, 2)],
    ['Owoce, g', d => fmt(d.fruit_fresh_g, 0)], ...['N', 'P', 'K', 'Ca', 'Mg', 'Fe'].map((n, i) => [`${n}, %`, d => fmt(d.tissue[i] / catalog.critical[i] * 100, 0)])];
  $('#table').innerHTML = `<table><tr>${cols.map(c => `<th class="n">${c[0]}</th>`).join('')}</tr>${days.map(d => `<tr>${cols.map(c => `<td class="n">${c[1](d)}</td>`).join('')}</tr>`).join('')}</table>`;
}

function showPlant(snapshots) {
  $('#plant-panel').hidden = false;
  if (!plantViewer) {
    plantViewer = new Viewer($('#plant-view'));
    plantViewer.onSelect = i => showCloseup([i]);
  }
  $('#day').max = snapshots.length - 1;
  $('#day').value = snapshots.length - 1;
  drawPlant(true);
}

function drawPlant(reframe) {
  if (!last) return;
  const s = last.snapshots[Number($('#day').value)], mode = $('#colour').value;
  $('#day-label').textContent = s.day;
  const count = {};
  s.organs.forEach(o => o.damage.forEach(d => { count[d.symptom] = (count[d.symptom] || 0) + 1; }));
  const found = Object.entries(count).map(([k, n]) => `${symptomLabels[k].toLowerCase()} (${n})`).join('; ');
  $('#plant-note').textContent = mode === 'auxin'
    ? 'Ciemniejszy kolor: więcej auksyny. Grubość pędu: siła transportu, czyli przyszłych wiązek przewodzących.'
    : `Kształt jest schematyczny, a liczba liści i owoców oraz korzenie wynikają z modelu. ${found ? `Organy z objawami: ${found}.` : 'Żaden organ nie ma objawów.'} Kliknij liść lub owoc, aby zobaczyć go z bliska. Kolory liści liczy model, a opisy obok mówią, jak objaw wygląda na prawdziwej roślinie.`;
  // One of the older leaves, one of the younger ones and a fruit: those with the most
  // kinds of damage, and among these the worst
  const all = kind => s.organs.map((_, i) => i).filter(i => s.graph.nodes[i].tissue_type === kind);
  const rank = i => s.organs[i].damage.length - s.organs[i].health;
  const worst = list => list.reduce((best, i) => (best === undefined || rank(i) > rank(best) ? i : best), undefined);
  const leaves = all('LeafPrimordium'), half = Math.ceil(leaves.length / 2);
  const picked = [leaves.slice(0, half), leaves.slice(half), all('Fruit')].map(worst);
  showCloseup(picked.filter((i, k) => i !== undefined && (k === 0 || s.organs[i].symptom)));
  // The frame of the last day is used throughout, so that growth stays visible
  const frame = reframe && new THREE.Box3().setFromPoints(last.snapshots[last.snapshots.length - 1].graph.nodes.map(n => vec(n.pos)));
  if (frame) frame.expandByPoint(vec([0, 0, -s.roots.pot.height]));
  rootPanel($('#root-zone'), s.roots, s.day, s.root_damage.map(d => ({ ...d, label: symptomLabels[d.symptom] })));
  plantViewer.show(cropModel(s, mode, symptomLabels), frame);
}
/** Large pictures of organs with the features that identify their damage */
function showCloseup(indices) {
  const s = last.snapshots[Number($('#day').value)];
  const kindOf = i => ({ LeafPrimordium: 'leaf', Fruit: 'fruit' })[s.graph.nodes[i].tissue_type];
  indices = indices.filter(kindOf);
  if (!indices.length) return;
  $('#closeup').innerHTML = '';
  for (const i of indices) $('#closeup').appendChild(closeup(s, i, kindOf(i)));
}

function closeup(s, i, kind) {
  const o = s.organs[i], n = s.graph.nodes[i], box = document.createElement('div');
  box.className = 'closeup';
  box.innerHTML = `<div class="picture"></div><div><h3>${esc(n.label[0].toUpperCase() + n.label.slice(1))} z bliska, dzień ${s.day}</h3>
    ${kind === 'leaf' ? '<label class="field">Pokaż <select><option value="">Wygląd liścia</option></select></label><p class="legend" hidden></p>' : ''}
    ${o.damage.length
    ? o.damage.map(d => `<p><b>${esc(symptomLabels[d.symptom])}</b> (nasilenie ${fmt(d.strength * 100, 0)}%)<br>${LOOK[d.symptom]}</p>`).join('')
    : '<p>Bez objawów.</p>'}</div>`;
  const picture = $('.picture', box);
  if (kind === 'fruit') picture.appendChild(drawFruit(damageMap(o), 480, seedOf(i), o.width_cm / o.size_cm));
  else {
    picture.appendChild(drawLeaf(o.tissue, 480, seedOf(i)));
    leafMaps(box, s.day, o, seedOf(i));
  }
  return box;
}

/** Lets the user look at nutrients, salt and water inside the leaf; the values are fetched
 *  when first needed */
function leafMaps(box, day, organ, seed) {
  const select = $('select', box), legend = $('.legend', box), picture = $('.picture', box), cultivation = last.input;
  let maps = null;
  const load = async () => {
    if (maps) return;
    maps = await api('/api/leaf', { cultivation, day, leaf: organ.leaf });
    select.insertAdjacentHTML('beforeend', maps.map((m, i) => `<option value="${i}">${esc(m.label)}</option>`).join(''));
  };
  const show = () => {
    const m = select.value === '' ? null : maps[Number(select.value)];
    legend.hidden = !m;
    if (!m) { picture.replaceChildren(drawLeaf(organ.tissue, 480, seed)); return; }
    const min = Math.min(...m.values), max = Math.max(...m.values);
    const digits = max - min < 2 ? 2 : max - min < 20 ? 1 : 0, value = v => `${fmt(v, digits)} ${m.unit}`;
    const canvas = drawLeafMap(m.values, min, max, 480);
    picture.replaceChildren(canvas);
    legend.innerHTML = `<span class="scale"><span>${value(min)}</span><i></i><span>${value(max)}</span></span>
      ${m.critical === null ? '' : `Poniżej ${value(m.critical)} brakuje go tkance: ${fmt(100 * m.values.filter(v => v < m.critical).length / m.values.length, 0)}% blaszki. `}<output>Wskaż miejsce na liściu, aby odczytać wartość.</output>`;
    canvas.addEventListener('pointermove', e => {
      const r = canvas.getBoundingClientRect(), scale = Math.min(r.width / canvas.width, r.height / canvas.height);
      const x = (e.clientX - r.left - r.width / 2) / (canvas.height * scale), t = 0.5 - (e.clientY - r.top - r.height / 2) / (canvas.height * scale);
      if (t <= 0 || t >= 1 || Math.abs(x) > halfWidth(t)) return;
      $('output', legend).textContent = `W tym miejscu: ${value(nodesNear(t, x).reduce((s, [node, w]) => s + w * m.values[node], 0))}`;
    });
  };
  load().catch(e => { legend.hidden = false; legend.textContent = `Nie udało się wczytać map: ${e.message}`; });
  select.addEventListener('change', show);
}
$('#day').addEventListener('input', () => drawPlant(false));
$('#colour').addEventListener('change', () => drawPlant(false));

// ── Auxin lab ───────────────────────────────────────────────────────────────
const syncLab = () => $$('[data-lab]').forEach(e => { e.hidden = e.dataset.lab !== $('#lab-mode').value; });
$('#lab-mode').addEventListener('change', syncLab);

$('#lab-form').addEventListener('submit', async e => {
  e.preventDefault();
  $('#lab-error').textContent = '';
  $('#lab-run').disabled = true;
  try {
    const mode = $('#lab-mode').value, body = { feedback_type: $('#lab-feedback').value };
    if (mode === 'run') body.preset = $('#lab-preset').value;
    for (const i of $$('#lab-form input')) if (!i.closest('[hidden]')) body[i.name] = number(i, labelOf(i));
    const r = await api(`/api/simulate/${mode}`, body);
    $('#lab-results').hidden = false;
    $('#lab-empty').hidden = true;
    const ci = r.metrics[r.metrics.length - 1].canalization_index;
    $('#lab-stats').innerHTML = [['Węzły', r.final_n_nodes], ['Krawędzie', r.final_n_edges], ['Wiązki (silne krawędzie)', r.canalized.length], ['Indeks kanalizacji', fmt(ci, 2)]]
      .map(([k, v]) => `<div><dt>${k}</dt><dd>${v}</dd></div>`).join('');
    const box = $('#lab-charts');
    box.innerHTML = '';
    lineChart(box, r.metrics.map(m => [m.time, m.canalization_index]), { title: 'Indeks kanalizacji', min: 0, max: 1, digits: 2, xLabel: 'czas', note: '0: przepływ równomierny, 1: jedna wiązka' });
    lineChart(box, r.metrics.map(m => [m.time, m.total_auxin]), { title: 'Auksyna w całej roślinie', min: 0, digits: 2, xLabel: 'czas' });
    labViewer ??= new Viewer($('#lab-view'));
    labViewer.show(labModel(r.graph), new THREE.Box3().setFromPoints(r.graph.nodes.map(n => vec(n.pos))));
  } catch (err) { $('#lab-error').textContent = err.message; }
  $('#lab-run').disabled = false;
});

// ── Start ───────────────────────────────────────────────────────────────────
(async () => {
  $('#month').innerHTML = [...Array(12)].map((_, i) => `<option value="${i + 1}">${new Date(2024, i, 1).toLocaleString('pl-PL', { month: 'long' })}</option>`).join('');
  syncLab();
  try {
    const [c, presets] = await Promise.all([api('/api/catalog'), api('/api/presets')]);
    catalog = c;
    setBlade(c.blade);
    symptomLabels = Object.fromEntries(c.symptoms.map(s => [s.id, s.label]));
    $('#symptoms').innerHTML = c.symptoms.map(s => `<label class="check"><input type="checkbox" value="${s.id}"> ${esc(s.label)}</label>`).join('');
    // A picture beside each symptom that has a typical look
    $$('#symptoms input').forEach(i => {
      const example = c.symptoms.find(s => s.id === i.value).example, rot = i.value === 'blossom_end_rot';
      if (!example && !rot) return;
      i.parentElement.title = LOOK[i.value];
      i.parentElement.prepend(rot ? drawFruit({ blossom_end_rot: 0.8 }, 96, 1, 0.75) : drawLeaf(example, 96));
    });
    $('#add-fertilizer').insertAdjacentHTML('beforeend', c.fertilizers.map((f, i) => `<option value="${i}">${esc(f.name)}</option>`).join(''));
    const options = l => l.map(p => `<option value="${esc(p.id)}">${esc(p.label)}</option>`).join('');
    $('#lab-preset').innerHTML = options(presets.presets);
    $('#lab-feedback').innerHTML = options(presets.feedback_types);
    $('#lab-feedback').value = 'quadratic';
    let saved = null;
    try { saved = JSON.parse(localStorage.getItem(STORAGE_KEY)); } catch (_) { /* start with the example */ }
    try { fill(withDefaults(saved ?? c.defaults)); } catch (_) { fill(c.defaults); }
    $('#crop-form').requestSubmit();
  } catch (e) { $('#form-error').textContent = e.message; }
})();
