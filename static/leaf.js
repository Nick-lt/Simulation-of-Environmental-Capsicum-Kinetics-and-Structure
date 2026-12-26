// What damage looks like inside one leaf or fruit.
//
// The crop model knows how badly each organ is affected by each deficiency; here that is
// spread over the blade. A point is given by t (0 = petiole, 1 = tip) and s (-1..1 =
// left..right margin). See "Wygląd uszkodzeń" in docs/MODEL.md.
'use strict';

const mix = (a, b, k) => { k = Math.min(Math.max(k, 0), 1); return [0, 1, 2].map(i => a[i] + (b[i] - a[i]) * k); };
const step = (lo, hi, x) => { const k = Math.min(Math.max((x - lo) / (hi - lo), 0), 1); return k * k * (3 - 2 * k); };

const GREEN = [46, 128, 58], VEIN = [120, 172, 98], YELLOW = [226, 210, 78], PALE = [240, 236, 170];
const PURPLE = [104, 52, 112], DARK_GREEN = [24, 74, 56], BROWN = [116, 70, 32], TAN = [176, 138, 88];

/** Smooth noise, 0..1 */
function noise(x, y, seed) {
  const h = (i, j) => { const v = Math.sin(i * 127.1 + j * 311.7 + seed * 74.7) * 43758.5453; return v - Math.floor(v); };
  const i = Math.floor(x), j = Math.floor(y), u = step(0, 1, x - i), v = step(0, 1, y - j);
  return (h(i, j) * (1 - u) + h(i + 1, j) * u) * (1 - v) + (h(i, j + 1) * (1 - u) + h(i + 1, j + 1) * u) * v;
}

/** Half the blade width at t, relative to blade length */
const halfWidth = t => 0.27 * Math.sin(Math.PI * Math.pow(t, 0.8));

/** Colour [r, g, b] of a point of a leaf; damage: {symptom: strength 0..1} */
function leafColour(t, s, damage, seed) {
  const d = k => damage[k] || 0;
  const a = Math.abs(s), w = halfWidth(t);
  const n = noise(t * 9, s * 4 + 7, seed), fine = noise(t * 34, s * 13 + 40, seed);
  // Distance to the midrib and to the nearest side vein, which run towards the tip
  const phase = (t - 0.24 * a) * 8 + (s < 0 ? 0.35 : 0);
  const side = Math.abs(phase - Math.round(phase)) / 8;
  const near = width => Math.max(1 - step(width * 0.4, width, a * w), (1 - step(width * 0.3, width * 0.8, side)) * (1 - 0.4 * a));
  // Distance to the margin; damage by the transpiration stream starts at the tip
  const margin = Math.min((1 - a) * w, (1 - t) * 0.5) / (0.3 + 0.9 * t) + (n - 0.5) * 0.035;

  let c = mix(GREEN, [38, 108, 48], fine * 0.5);
  c = mix(c, VEIN, 0.75 * near(0.012));

  // N: the whole blade fades evenly, veins included
  c = mix(c, YELLOW, d('old_leaves_yellow') * (0.8 + 0.3 * t));
  // Mg: yellow between the veins, broad green bands along them and a green base
  const mg = d('old_leaves_interveinal');
  c = mix(c, YELLOW, 1.25 * mg * (1 - near(0.042)) * step(0.02, 0.3, t + 0.15 * a));
  c = mix(c, BROWN, step(0.68, 0.78, n) * step(0.75, 1, mg) * (1 - near(0.05)));
  // Fe: fine green net on a yellow, finally almost white blade
  const fe = d('young_leaves_interveinal');
  c = mix(c, mix(YELLOW, PALE, step(0.4, 1, fe)), 1.2 * fe * (1 - near(0.016) * (1 - 0.6 * step(0.7, 1, fe))));
  // P: dull dark green, purple spreading from veins and margins
  const p = d('purple_leaves');
  c = mix(c, DARK_GREEN, 0.9 * p);
  c = mix(c, PURPLE, p * (0.35 + 0.65 * Math.max(near(0.035), 1 - step(0, 0.08, margin), n * 0.8)));
  // K: yellow margin that dies from the edge inwards, later spots between the veins
  const k = d('old_leaf_edges_burnt');
  if (k > 0) {
    const yellow = 0.05 + 0.16 * k, dead = 0.12 * step(0.2, 1, k);
    c = mix(c, YELLOW, (1 - step(yellow * 0.5, yellow, margin)) * Math.min(1, 2.5 * k));
    c = mix(c, YELLOW, 0.7 * step(0.52, 0.62, n) * step(0.4, 0.9, k) * (1 - near(0.03)));
    c = mix(c, BROWN, step(0.64, 0.7, n) * step(0.5, 0.9, k) * (1 - near(0.03)));
    if (dead > 0) c = mix(c, mix(BROWN, TAN, fine * 0.5), 1 - step(dead * 0.85, dead, margin));
  }
  // Salt: tip and edge scorched with a sharp border and hardly any yellow
  const salt = d('leaf_tip_burn_salt_crust');
  if (salt > 0) {
    const dead = 0.11 * salt;
    c = mix(c, [82, 48, 26], 1 - step(dead, dead + 0.012, margin));
    c = mix(c, TAN, 1 - step(dead * 0.8, dead * 0.9, margin));
  }
  // Ca: pale young blade with ragged dead margins (the shape is distorted as well)
  const ca = d('young_leaves_deformed');
  if (ca > 0) {
    c = mix(c, [150, 178, 92], 0.6 * ca);
    c = mix(c, BROWN, 1 - step(0.8, 1, margin / (ca * 0.13 * (0.3 + 1.4 * fine))));
  }
  // Wilting only dulls the colour; the droop is in the shape
  return mix(c, [122, 132, 96], 0.45 * Math.max(d('wilting'), d('wilting_wet_soil')));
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

/** Flat picture of a leaf (tip up) or fruit (blossom end down), h pixels high */
function drawOrgan(kind, damage, h, seed = 1, aspect = 0.25) {
  if (kind === 'fruit') {
    return paint(Math.round(h * Math.max(aspect, 0.2)), h, (x, y) => {
      const r = fruitProfile(y, aspect > 0.6), s = (x * 2 - 1) / Math.max(r, 1e-6);
      if (Math.abs(s) > 1) return null;
      return fruitColour(y, Math.asin(s), damage, seed).map(v => v * (0.65 + 0.35 * Math.sqrt(1 - s * s)));
    });
  }
  const deform = damage.young_leaves_deformed || 0;
  return paint(Math.round(h * 0.62), h, (x, y) => {
    const t = 1 - y, across = (x - 0.5) * 0.62 - deform * 0.05 * Math.sin(t * 7);
    const w = halfWidth(t) * (1 - deform * (0.2 + 0.25 * noise(t * 7, across > 0 ? 3 : 9, seed)));
    return Math.abs(across) <= w ? leafColour(t, across / w, damage, seed) : null;
  });
}

/** Fruit radius along its length, relative to the largest one */
const fruitProfile = (t, blunt) => blunt
  ? Math.min(1, Math.sqrt(Math.max(0, 1 - Math.pow(Math.abs(t * 2 - 1), 5)))) * (1 - 0.2 * t)
  : Math.sqrt(Math.min(1, t * 12)) * Math.pow(1 - t, 0.45) * (0.95 + 0.1 * t);

/** How each kind of damage can be told from similar ones */
const LOOK = {
  old_leaves_yellow: 'Brak azotu. Cały liść blednie równo, razem z nerwami. Brzegi nie zasychają. Zaczyna się od dołu rośliny.',
  old_leaves_interveinal: 'Brak magnezu. Żółkną pola między nerwami, a wzdłuż nerwów i u nasady zostają szerokie zielone pasy. Stare liście.',
  old_leaf_edges_burnt: 'Brak potasu. Brzeg najpierw żółknie, potem brązowieje i zasycha. Między martwą a zieloną tkanką widać żółty pas. Później pojawiają się plamy w środku blaszki.',
  young_leaves_interveinal: 'Brak żelaza. Cienka zielona siatka nerwów na żółtym, z czasem prawie białym tle. Najmłodsze liście.',
  young_leaves_deformed: 'Brak wapnia. Młody liść pofalowany i skręcony, z postrzępionym, zaschniętym brzegiem.',
  purple_leaves: 'Brak fosforu. Liść ciemny i matowy, fiolet idzie od nerwów i brzegów, najmocniej od spodu.',
  leaf_tip_burn_salt_crust: 'Zasolenie. Zaschnięta końcówka i wąski brzeg, z ostrą granicą i prawie bez żółtego pasa. Tym różni się od braku potasu.',
  wilting: 'Liść zwisa i matowieje, ale nie zmienia wyraźnie koloru.',
  wilting_wet_soil: 'Liść zwisa mimo mokrego podłoża, bo korzeniom brakuje tlenu.',
  blossom_end_rot: 'Brak wapnia w owocu. Zapadnięta plama przy czubku owocu: jasnobrązowa obwódka, ciemniejszy środek. Oparzenie słoneczne jest białe i leży od strony słońca.',
};
