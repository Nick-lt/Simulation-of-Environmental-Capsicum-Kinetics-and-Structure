// Root zone: a section through the pot and the root system in 3D. Positions, dead roots,
// water, air and salt come from the server (src/roots.rs); here they only become colours.
'use strict';

const ROOT_YOUNG = [250, 246, 228], ROOT_OLD = [214, 180, 128], SOIL = [138, 112, 88];
/** By cause, in the order of `Harm` in src/roots.rs */
const ROOT_DEAD = [
  { colour: [42, 28, 22], label: 'zgniłe (brak tlenu)' },
  { colour: [178, 172, 160], label: 'zaschnięte' },
  { colour: [196, 78, 24], label: 'spalone solą' },
  { colour: [196, 78, 24], label: 'uszkodzone kwasem' },
];

/** Colour of a segment: white when young, tan when old, then by what killed it */
function rootColour(view, i) {
  let c = mix(ROOT_OLD, ROOT_YOUNG, view.young[i] / 40);
  const dead = view.dead[i], all = dead.reduce((a, b) => a + b, 0);
  if (!all) return c;
  const killed = [0, 1, 2].map(k => dead.reduce((s, d, h) => s + d * ROOT_DEAD[h].colour[k], 0) / all);
  return mix(c, killed, Math.min(1, all / 70));
}

/** The scale starts at 0, so that small differences do not look large */
const ROOT_MAPS = [
  { key: 'water', label: 'Woda', unit: '% objętości' },
  { key: 'air', label: 'Powietrze w porach', unit: '% objętości', note: 'Dobrze jest mieć co najmniej 10%.' },
  { key: 'oxygen', label: 'Tlen', unit: 'kPa', max: 21, note: 'W powietrzu jest 21 kPa. Poniżej 8 korzenie rosną wolniej, poniżej 2 obumierają.' },
  { key: 'ec', label: 'Zasolenie (EC)', unit: 'mS/cm', note: 'Przy wodzie po odcieknięciu. W suchej warstwie roztwór jest mocniejszy.' },
  { key: 'live', label: 'Żywe korzenie', unit: 'g/l' },
  { key: 'dead_roots', label: 'Martwe korzenie', unit: 'g/l' },
];

const mapTop = (map, values) => map.max ?? Math.max(...values, 1e-9);

/** Section through the pot, h pixels high; the background shows one quantity by layer */
function drawRootZone(view, map, h) {
  const { radius, height } = view.pot, scale = h / (height + 1), w = Math.round(2 * (radius + 0.5) * scale);
  const canvas = document.createElement('canvas');
  canvas.width = w;
  canvas.height = h;
  const ctx = canvas.getContext('2d'), rgb = c => `rgb(${c.map(Math.round).join()})`;
  const at = p => [w / 2 + p[0] / 10 * scale, -p[2] / 10 * scale + scale * 0.5];
  const values = map ? view[map.key] : null, n = view.water.length;
  for (let l = 0; l < n; l++) {
    ctx.fillStyle = rgb(values ? mix(MAP_LOW, MAP_HIGH, values[l] / mapTop(map, values)) : SOIL);
    ctx.fillRect(0, scale * 0.5 + l * height / n * scale, w, height / n * scale + 1);
  }
  ctx.lineCap = 'round';
  // From the back to the front
  const order = view.ends.map((_, i) => i).sort((a, b) => view.ends[b][1] - view.ends[a][1]);
  for (const i of order) {
    const from = view.parents[i] < 0 ? [0, 0, 0] : view.ends[view.parents[i]];
    ctx.strokeStyle = rgb(rootColour(view, i));
    ctx.lineWidth = [0.34, 0.2, 0.12][view.orders[i]] * scale;
    ctx.beginPath();
    ctx.moveTo(...at(from));
    ctx.lineTo(...at(view.ends[i]));
    ctx.stroke();
  }
  return canvas;
}

/** Panel with the section, the choice of maps and what is wrong with the roots */
function rootPanel(box, view, day, symptoms) {
  const keep = $('select', box)?.value ?? '';
  const swatch = (c, text) => `<span><i class="swatch" style="background:rgb(${c.map(Math.round).join()})"></i>${text}</span>`;
  const used = ROOT_DEAD.filter((_, h) => view.dead.some(d => d[h] > 5));
  box.innerHTML = `<div class="picture"></div><div><h3>Korzenie, dzień ${day}</h3>
    <label class="field">Tło <select><option value="">Podłoże</option>${ROOT_MAPS.map((m, i) => `<option value="${i}">${m.label}</option>`).join('')}</select></label>
    <p class="legend" hidden></p>
    <p class="hint swatches">${swatch(ROOT_YOUNG, 'młode')}${swatch(ROOT_OLD, 'stare')}${used.map(d => swatch(d.colour, d.label)).join('')}</p>
    ${symptoms.length ? symptoms.map(s => `<p><b>${esc(s.label)}</b> (nasilenie ${fmt(Math.min(s.strength, 1) * 100, 0)}%)<br>${LOOK[s.symptom]}</p>`).join('') : '<p>Bez objawów.</p>'}
    <p class="hint">${view.pot.open ? 'Grunt' : 'Doniczka'}: głębokość ${fmt(view.pot.height, 0)} cm, średnica ${fmt(2 * view.pot.radius, 0)} cm. Każda kreska to korzeń z drobnymi korzonkami, których nie widać osobno.</p></div>`;
  const select = $('select', box), legend = $('.legend', box);
  const show = () => {
    const map = select.value === '' ? null : ROOT_MAPS[Number(select.value)], canvas = drawRootZone(view, map, 560);
    $('.picture', box).replaceChildren(canvas);
    legend.hidden = !map;
    if (!map) return;
    const v = view[map.key], digits = Math.max(...v) < 10 ? 1 : 0, value = x => `${fmt(x, digits)} ${map.unit}`;
    legend.innerHTML = `<span class="scale"><span>${value(0)}</span><i></i><span>${value(mapTop(map, v))}</span></span>${map.note ?? ''}<output>Wskaż warstwę, aby odczytać wartość.</output>`;
    canvas.addEventListener('pointermove', e => {
      const r = canvas.getBoundingClientRect(), l = Math.min(v.length - 1, Math.max(0, Math.floor((e.clientY - r.top) / r.height * v.length)));
      $('output', legend).textContent = `Na głębokości ${fmt((l + 0.5) * view.pot.height / v.length, 0)} cm: ${value(v[l])}`;
    });
  };
  select.value = keep;
  select.addEventListener('change', show);
  show();
}

/** The whole root system as one mesh of thin prisms, and the outline of the pot */
function rootModel(view) {
  const pos = [], colour = [], index = [], up = new THREE.Vector3(0, 1, 0), side = new THREE.Vector3(1, 0, 0);
  view.ends.forEach((end, i) => {
    const p = view.parents[i] < 0 ? [0, 0, 0] : view.ends[view.parents[i]];
    const a = vec(p.map(x => x / 10)), b = vec(end.map(x => x / 10)), d = b.clone().sub(a);
    if (d.length() < 1e-6) return;
    const u = new THREE.Vector3().crossVectors(d, Math.abs(d.y) > 0.9 * d.length() ? side : up).normalize();
    const v = new THREE.Vector3().crossVectors(d, u).normalize(), r = [0.2, 0.11, 0.07][view.orders[i]], first = pos.length / 3;
    const c = rootColour(view, i).map(x => x / 255);
    for (const q of [a, b]) for (let k = 0; k < 4; k++) {
      const e = q.clone().addScaledVector(u, r * Math.cos(k * Math.PI / 2)).addScaledVector(v, r * Math.sin(k * Math.PI / 2));
      pos.push(e.x, e.y, e.z);
      colour.push(...c);
    }
    for (let k = 0; k < 4; k++) { const m = (k + 1) % 4; index.push(first + k, first + m, first + 4 + k, first + m, first + 4 + m, first + 4 + k); }
  });
  const geometry = new THREE.BufferGeometry();
  geometry.setAttribute('position', new THREE.Float32BufferAttribute(pos, 3));
  geometry.setAttribute('color', new THREE.Float32BufferAttribute(colour, 3));
  geometry.setIndex(index);
  geometry.computeVertexNormals();
  const roots = new THREE.Mesh(geometry, new THREE.MeshStandardMaterial({ vertexColors: true, roughness: 0.9, side: THREE.DoubleSide }));
  const { radius, height, open } = view.pot, parts = [roots];
  if (!open) {
    const pot = new THREE.Mesh(new THREE.CylinderGeometry(radius, radius, height, 40, 1, true),
      new THREE.MeshStandardMaterial({ color: 0xa65f3e, transparent: true, opacity: 0.16, side: THREE.DoubleSide, depthWrite: false }));
    pot.position.y = -height / 2;
    parts.push(pot);
  }
  return parts;
}
