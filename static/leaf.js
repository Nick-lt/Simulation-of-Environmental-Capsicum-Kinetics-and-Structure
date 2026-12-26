// Pictures of leaves and fruits.
//
// Leaves: the server computes pigments and dead tissue in every node of the blade
// (src/blade.rs); here they only become colours. Fruits: the model gives the extent of
// blossom-end rot, its look is drawn by rule. See docs/MODEL.md.
'use strict';

const mix = (a, b, k) => { k = Math.min(Math.max(k, 0), 1); return [0, 1, 2].map(i => a[i] + (b[i] - a[i]) * k); };
const step = (lo, hi, x) => { const k = Math.min(Math.max((x - lo) / (hi - lo), 0), 1); return k * k * (3 - 2 * k); };

const GREEN = [46, 128, 58], VEIN = [120, 172, 98], YELLOW = [226, 210, 78], PALE = [240, 236, 170];
const PURPLE = [104, 52, 112], PURPLE_GREEN = [78, 50, 92], BROWN = [116, 70, 32], TAN = [176, 138, 88];

/** Smooth noise, 0..1 */
function noise(x, y, seed) {
  const h = (i, j) => { const v = Math.sin(i * 127.1 + j * 311.7 + seed * 74.7) * 43758.5453; return v - Math.floor(v); };
  const i = Math.floor(x), j = Math.floor(y), u = step(0, 1, x - i), v = step(0, 1, y - j);
  return (h(i, j) * (1 - u) + h(i + 1, j) * u) * (1 - v) + (h(i, j + 1) * (1 - u) + h(i + 1, j + 1) * u) * v;
}

/** Half the blade width at t, relative to blade length; the same as in src/blade.rs */
const halfWidth = t => 0.27 * Math.sin(Math.PI * Math.pow(t, 0.8));

// Grid of the leaf model: `at[row][column]` = node, or undefined outside the blade
const blade = { rows: 0, columns: 0, at: [], vein: [], size: 0 };

function setBlade({ cell, vein }) {
  blade.rows = Math.max(...cell.map(c => c[0])) + 1;
  blade.columns = Math.max(...cell.map(c => c[1])) + 1;
  blade.at = Array.from({ length: blade.rows }, () => []);
  cell.forEach(([r, c], i) => { blade.at[r][c] = i; });
  blade.vein = vein;
  blade.size = cell.length;
}

/** Nodes around a point (t along, x across, relative to the length) with their weights */
function nodesNear(t, x) {
  const r = t * blade.rows - 0.5, c = x * blade.rows + (blade.columns - 1) / 2;
  const r0 = Math.floor(r), c0 = Math.floor(c), near = [];
  let sum = 0;
  for (const [i, j] of [[r0, c0], [r0 + 1, c0], [r0, c0 + 1], [r0 + 1, c0 + 1]]) {
    const node = blade.at[i]?.[j], w = (1 - Math.abs(r - i)) * (1 - Math.abs(c - j));
    if (node !== undefined && w > 0) { near.push([node, w]); sum += w; }
  }
  if (sum > 1e-3) return near.map(([node, w]) => [node, w / sum]);
  // Just outside the grid: the nearest node towards the midrib
  const row = blade.at[Math.min(Math.max(Math.round(r), 0), blade.rows - 1)], mid = (blade.columns - 1) / 2;
  for (let j = Math.round(c); j !== mid; j += Math.sign(mid - j)) if (row[j] !== undefined) return [[row[j], 1]];
  return [[row[mid], 1]];
}

/** Chlorophyll, carotenoids, anthocyanin and dead tissue of every node, 0..15 */
const decodeTissue = code => Uint8Array.from(code, c => parseInt(c, 16));

/** Colour of a point of a leaf. It depends only on what the tissue there contains. */
function leafColour(t, x, tissue, seed) {
  const near = nodesNear(t, x);
  const value = k => near.reduce((v, [node, w]) => v + w * tissue[k * blade.size + node] / 15, 0);
  const vein = near.reduce((v, [node, w]) => v + w * blade.vein[node], 0);
  const chlorophyll = value(0), fine = noise(t * 34, x * 50 + 40, seed);
  let c = mix(PALE, YELLOW, value(1));
  c = mix(c, mix(GREEN, [38, 108, 48], fine * 0.5), Math.pow(chlorophyll, 0.8));
  c = mix(c, chlorophyll > 0.5 ? PURPLE_GREEN : PURPLE, 0.8 * value(2));
  c = mix(c, VEIN, 0.4 * vein);
  const dead = value(3);
  c = mix(c, mix(BROWN, TAN, fine * 0.5), 1.15 * dead);
  return mix(c, TAN, 0.4 * vein * dead);
}

/** Colour of a fruit; t: 0 = stalk, 1 = blossom end; angle in radians */
function fruitColour(t, angle, damage, seed) {
  const rot = damage.blossom_end_rot || 0;
  const round = noise(Math.cos(angle) * 2 + 5, Math.sin(angle) * 2 + t * 5, seed);
  const c = mix([205, 40, 28], [160, 22, 20], t * 0.5);
  if (!rot) return c;
  // Water-soaked rim, tan ring, darkening centre
  const inside = t - (1 - 0.12 - 0.33 * rot) + 0.07 * Math.cos(angle) + (round - 0.5) * 0.1;
  let out = mix(c, [146, 92, 48], step(-0.03, 0, inside));
  out = mix(out, TAN, step(0, 0.025, inside));
  return mix(out, [58, 36, 24], step(0.05, 0.16, inside) * (0.4 + 0.6 * rot));
}

const damageMap = organ => Object.fromEntries((organ.damage || []).map(d => [d.symptom, d.strength]));

function paint(w, h, colour) {
  const canvas = document.createElement('canvas');
  canvas.width = w;
  canvas.height = h;
  const ctx = canvas.getContext('2d'), img = ctx.createImageData(w, h);
  for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) {
    const c = colour((x + 0.5) / w, (y + 0.5) / h);
    if (c) img.data.set([c[0], c[1], c[2], 255], (y * w + x) * 4);
  }
  ctx.putImageData(img, 0, 0);
  return canvas;
}

/** Flat picture of a leaf (tip up), h pixels high; colour(t, x) */
const drawBlade = (h, colour) => paint(Math.round(h * 0.56), h, (px, py) => {
  const t = 1 - py, x = (px - 0.5) * 0.56;
  return Math.abs(x) <= halfWidth(t) ? colour(t, x) : null;
});
function drawLeaf(code, h, seed = 1) {
  const tissue = decodeTissue(code);
  return drawBlade(h, (t, x) => leafColour(t, x, tissue, seed));
}

/** Map of one quantity inside a leaf: light = little, dark = much */
function drawLeafMap(values, min, max, h) {
  return drawBlade(h, (t, x) => {
    const v = nodesNear(t, x).reduce((s, [node, w]) => s + w * values[node], 0);
    return mix(MAP_LOW, MAP_HIGH, (v - min) / Math.max(max - min, 1e-9));
  });
}
const MAP_LOW = [204, 227, 253], MAP_HIGH = [14, 61, 126];

/** Flat picture of a fruit (blossom end down), h pixels high */
const drawFruit = (damage, h, seed = 1, aspect = 0.25) => paint(Math.round(h * Math.max(aspect, 0.2)), h, (x, y) => {
  const r = fruitProfile(y, aspect > 0.6), s = (x * 2 - 1) / Math.max(r, 1e-6);
  if (Math.abs(s) > 1) return null;
  return fruitColour(y, Math.asin(s), damage, seed).map(v => v * (0.65 + 0.35 * Math.sqrt(1 - s * s)));
});

/** Fruit radius along its length, relative to the largest one */
const fruitProfile = (t, blunt) => blunt
  ? Math.min(1, Math.sqrt(Math.max(0, 1 - Math.pow(Math.abs(t * 2 - 1), 5)))) * (1 - 0.2 * t)
  : Math.sqrt(Math.min(1, t * 12)) * Math.pow(1 - t, 0.45) * (0.95 + 0.1 * t);

/** How each kind of damage looks on a real plant and how it can be told from similar ones */
const LOOK = {
  old_leaves_yellow: 'Brak azotu. Cały liść blednie równo, razem z nerwami. Brzegi nie zasychają. Zaczyna się od dołu rośliny.',
  old_leaves_interveinal: 'Brak magnezu. Żółkną pola między nerwami, a wzdłuż nerwów i u nasady zostają szerokie zielone pasy. Stare liście.',
  old_leaf_edges_burnt: 'Brak potasu. Brzeg najpierw żółknie, potem brązowieje i zasycha. Między martwą a zieloną tkanką widać żółty pas. Później pojawiają się plamy w środku blaszki.',
  young_leaves_interveinal: 'Brak żelaza. Cienka zielona siatka nerwów na żółtym, z czasem prawie białym tle. Najmłodsze liście.',
  young_leaves_deformed: 'Brak wapnia. Młody liść pofalowany i skręcony, z postrzępionym, zaschniętym brzegiem.',
  purple_leaves: 'Brak fosforu. Liść ciemny i matowy, fiolet idzie od nerwów i brzegów, najmocniej od spodu.',
  leaf_tip_burn_salt_crust: 'Zasolenie. Zaschnięta końcówka i wąski brzeg, z ostrą granicą i prawie bez żółtego pasa. Tym różni się od braku potasu.',
  drought_scorch: 'Po przesuszeniu. Zasychają końcówka i pola między nerwami, bo tam woda dociera na końcu. Uszkodzenia zostają także po podlaniu.',
  wilting: 'Liść zwisa i matowieje, ale nie zmienia wyraźnie koloru.',
  wilting_wet_soil: 'Liść zwisa mimo mokrego podłoża, bo korzeniom brakuje tlenu.',
  blossom_end_rot: 'Brak wapnia w owocu. Zapadnięta plama przy czubku owocu: jasnobrązowa obwódka, ciemniejszy środek. Oparzenie słoneczne jest białe i leży od strony słońca.',
  roots_rotten: 'Brak tlenu. Korzenie brązowe lub czarne i miękkie, kora schodzi z nich jak rękawiczka, podłoże pachnie stęchlizną. Zaczyna się tam, gdzie stoi woda.',
  roots_dry: 'Przesuszenie. Drobne korzonki szarobrązowe, kruche i łamliwe, bryła odchodzi od ścian doniczki.',
  roots_burnt: 'Sól lub kwas. Końcówki rdzawe i martwe, za nimi krótkie, gęste odgałęzienia, mało białych korzonków. Najgorzej tam, gdzie podłoże wysycha i roztwór gęstnieje.',
  root_bound: 'Za mała doniczka. Korzenie owijają się po ścianie i tworzą filc na dnie, bryła trzyma kształt doniczki.',
  roots_shallow: 'Korzenie są tylko u góry, dół bryły pusty. Na dole brakuje tlenu albo wody.',
};
