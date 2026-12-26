// 3D view shared by the diagnosis plant and the auxin lab. Model z is up.
'use strict';

const vec = p => new THREE.Vector3(p[0], p[2], p[1]);

class Viewer {
  constructor(container) {
    this.container = container;
    this.labels = new Map();
    try {
      this.renderer = new THREE.WebGLRenderer({ antialias: true });
    } catch (_) {
      container.innerHTML = '<p class="empty">Ta przeglądarka nie obsługuje WebGL, więc widok 3D jest niedostępny.</p>';
      return;
    }
    this.scene = new THREE.Scene();
    this.scene.background = new THREE.Color(0xdfe8e4);
    this.camera = new THREE.PerspectiveCamera(40, 1, 0.1, 5000);
    this.renderer.setPixelRatio(Math.min(window.devicePixelRatio, 2));
    container.appendChild(this.renderer.domElement);
    this.controls = new THREE.OrbitControls(this.camera, this.renderer.domElement);
    this.scene.add(new THREE.HemisphereLight(0xffffff, 0xd8dccb, 0.85));
    const sun = new THREE.DirectionalLight(0xfff4e0, 0.35);
    sun.position.set(40, 90, 60);
    this.scene.add(sun);
    this.tip = document.createElement('div');
    this.tip.className = 'tip';
    this.tip.hidden = true;
    container.appendChild(this.tip);

    this.controls.addEventListener('change', () => this.render());
    new ResizeObserver(() => this.resize()).observe(container);
    this.renderer.domElement.addEventListener('pointermove', e => this.hover(e));
    this.renderer.domElement.addEventListener('pointerleave', () => { this.tip.hidden = true; });
  }

  resize() {
    const { clientWidth: w, clientHeight: h } = this.container;
    if (!w || !h) return;
    this.renderer.setSize(w, h);
    this.camera.aspect = w / h;
    this.camera.updateProjectionMatrix();
    this.render();
  }

  render() { this.renderer.render(this.scene, this.camera); }

  hover(e) {
    if (!this.group) return;
    const r = this.renderer.domElement.getBoundingClientRect();
    const ray = new THREE.Raycaster();
    ray.setFromCamera(new THREE.Vector2((e.clientX - r.left) / r.width * 2 - 1, 1 - (e.clientY - r.top) / r.height * 2), this.camera);
    const hit = ray.intersectObjects(this.group.children).find(h => h.object.userData.label);
    this.tip.hidden = !hit;
    if (!hit) return;
    this.tip.textContent = hit.object.userData.label;
    this.tip.style.left = `${Math.min(e.clientX - r.left + 14, r.width - this.tip.offsetWidth - 4)}px`;
    this.tip.style.top = `${e.clientY - r.top + 14}px`;
  }

  /** Replaces the content; `frame` (bounding box) repositions the camera */
  show(group, frame) {
    if (!this.renderer) return;
    if (this.group) {
      this.scene.remove(this.group);
      this.group.traverse(o => { o.geometry?.dispose(); o.material?.dispose(); });
    }
    this.group = group;
    this.scene.add(group);
    if (frame) {
      const centre = frame.getCenter(new THREE.Vector3());
      const radius = Math.max(frame.getSize(new THREE.Vector3()).length() / 2, 1);
      this.controls.target.copy(centre);
      this.camera.position.copy(centre).add(new THREE.Vector3(0.6, 0.3, 1).normalize().multiplyScalar(radius / Math.sin(0.34)));
      this.controls.update();
    }
    this.resize();
  }
}

const matte = (color, extra = {}) => new THREE.MeshStandardMaterial({ color, roughness: 0.75, metalness: 0, ...extra });

function cylinder(a, b, r, color) {
  const d = new THREE.Vector3().subVectors(b, a);
  const m = new THREE.Mesh(new THREE.CylinderGeometry(r, r, d.length(), 8), matte(color));
  m.position.addVectors(a, b).multiplyScalar(0.5);
  m.quaternion.setFromUnitVectors(new THREE.Vector3(0, 1, 0), d.normalize());
  return m;
}

function sphere(p, r, color) {
  const m = new THREE.Mesh(new THREE.SphereGeometry(r, 14, 10), matte(color));
  m.position.copy(p);
  return m;
}

/** Undirected connections with the stronger of the two transport directions */
function connections(graph) {
  const links = new Map();
  for (const e of graph.edges) {
    const key = e.source < e.target ? `${e.source}-${e.target}` : `${e.target}-${e.source}`;
    const old = links.get(key);
    if (!old || e.strength > old.strength) links.set(key, e);
  }
  return [...links.values()];
}

/** Leaf blade: pointed ellipse, folded slightly along the midrib */
function leafGeometry(length) {
  const n = 10, pos = [], idx = [];
  for (let i = 0; i <= n; i++) {
    const t = i / n, w = 0.27 * length * Math.sin(Math.PI * Math.pow(t, 0.8)), sag = -0.18 * length * t * t;
    pos.push(-w, sag + w * 0.25, t * length, 0, sag, t * length, w, sag + w * 0.25, t * length);
  }
  for (let i = 0; i < n; i++) {
    const a = i * 3;
    idx.push(a, a + 3, a + 1, a + 1, a + 3, a + 4, a + 1, a + 4, a + 2, a + 2, a + 4, a + 5);
  }
  const g = new THREE.BufferGeometry();
  g.setAttribute('position', new THREE.Float32BufferAttribute(pos, 3));
  g.setIndex(idx);
  g.computeVertexNormals();
  return g;
}

// What a fully developed symptom does to leaf colour
const SYMPTOM_COLOUR = {
  old_leaves_yellow: 0xe3cf3a, old_leaves_interveinal: 0xd8d05a, old_leaf_edges_burnt: 0xa87a35,
  young_leaves_interveinal: 0xf0ea7a, young_leaves_deformed: 0x9a7b45, purple_leaves: 0x7a3f86,
  leaf_tip_burn_salt_crust: 0xb98a4a, wilting: 0x9aa06a, wilting_wet_soil: 0x9aa06a,
};

/** Plant of the diagnosis tab; lengths are centimetres */
function cropModel(snapshot, mode, symptomLabels) {
  const g = new THREE.Group();
  const { nodes, edges } = snapshot.graph, organs = snapshot.organs;
  const auxins = nodes.map(n => n.auxin), aMax = Math.max(...auxins), aMin = Math.min(...auxins);
  const byAuxin = i => new THREE.Color(0xcce3fd).lerp(new THREE.Color(0x0e3d7e), (auxins[i] - aMin) / Math.max(aMax - aMin, 1e-9));
  const links = connections(snapshot.graph);
  const sMax = Math.max(...edges.map(e => e.strength), 1e-9);

  // Pipe model: a stem is as thick as the leaves above it require
  const parent = new Map();
  for (const e of snapshot.graph.edges) if (e.target < e.source) parent.set(e.source, e.target);
  const load = nodes.map(n => (n.tissue_type === 'LeafPrimordium' ? 1 : 0));
  for (let i = nodes.length - 1; i > 0; i--) if (parent.has(i)) load[parent.get(i)] += load[i];

  for (const e of links) {
    const up = Math.max(e.source, e.target), low = Math.min(e.source, e.target);
    const type = nodes[up].tissue_type;
    if (type === 'Fruit' || type === 'LeafPrimordium' && mode === 'health') {
      g.add(cylinder(vec(nodes[low].pos), vec(nodes[up].pos), 0.08, 0x6f9a4e));
      continue;
    }
    const root = type === 'Root';
    const r = mode === 'auxin' ? 0.06 + 0.5 * Math.sqrt(e.strength / sMax) : root ? 0.22 : 0.1 + 0.07 * Math.sqrt(load[up]);
    const color = mode === 'auxin' ? byAuxin(up) : root ? new THREE.Color(0xa5835f).lerp(new THREE.Color(0x4a3524), 1 - organs[up].health) : 0x6f9a4e;
    g.add(cylinder(vec(nodes[low].pos), vec(nodes[up].pos), r, color));
  }

  nodes.forEach((n, i) => {
    const o = organs[i], p = vec(n.pos);
    let mesh;
    if (n.tissue_type === 'LeafPrimordium') {
      const color = mode === 'auxin' ? byAuxin(i)
        : new THREE.Color(0x2f8f3f).lerp(new THREE.Color(SYMPTOM_COLOUR[o.symptom] ?? 0x2f8f3f), Math.min(1, 1.2 * (1 - o.health)));
      mesh = new THREE.Mesh(leafGeometry(o.size_cm), matte(color, { side: THREE.DoubleSide }));
      const from = vec(nodes[parent.get(i)].pos);
      mesh.position.copy(from).lerp(p, 0.4);
      mesh.lookAt(mesh.position.clone().add(p.clone().sub(from)));
    } else if (n.tissue_type === 'Fruit') {
      const blunt = o.width_cm > 0.6 * o.size_cm, w = o.width_cm / 2;
      mesh = new THREE.Mesh(new THREE.CylinderGeometry(w, w * (blunt ? 0.7 : 0.25), o.size_cm, 14), matte(mode === 'auxin' ? byAuxin(i) : 0xcf2a1e, { roughness: 0.35 }));
      mesh.position.copy(p);
      if (o.symptom && mode === 'health') {
        const spot = sphere(p.clone().add(new THREE.Vector3(0, -o.size_cm * 0.45, 0)), w * (blunt ? 0.75 : 0.6), 0x2a1c14);
        spot.userData.label = `${n.label}: ${symptomLabels[o.symptom]}`;
        g.add(spot);
      }
    } else if (n.tissue_type === 'Meristem') {
      mesh = sphere(p, 0.35, mode === 'auxin' ? byAuxin(i) : 0x9fce5a);
    } else return;
    const state = mode === 'auxin' ? `auksyna ${fmt(n.auxin, 2)}` : o.symptom ? symptomLabels[o.symptom] : n.tissue_type === 'Meristem' ? '' : 'bez objawów';
    mesh.userData.label = state ? `${n.label}: ${state}` : n.label;
    g.add(mesh);
  });
  const soil = new THREE.Mesh(new THREE.CircleGeometry(14, 40), new THREE.MeshStandardMaterial({ color: 0x5b4634, transparent: true, opacity: 0.55, side: THREE.DoubleSide, roughness: 1 }));
  soil.rotation.x = -Math.PI / 2;
  g.add(soil);
  return g;
}

const TISSUE_COLOUR = { Meristem: 0xe0a800, Internode: 0x6f9a4e, LeafPrimordium: 0x2f8f3f, Fruit: 0xcf2a1e, Root: 0x9b7653, Vascular: 0x6f9a4e };

/** Abstract graph of the auxin lab: thickness = transporter strength */
function labModel(graph) {
  const g = new THREE.Group();
  const at = new Map(graph.nodes.map(n => [n.id, vec(n.pos)]));
  const links = connections(graph);
  const sMax = Math.max(...links.map(e => e.strength), 1e-9);
  const unit = links.length ? links.reduce((s, e) => s + e.length, 0) / links.length : 1;
  for (const e of links) {
    const a = at.get(e.source), b = at.get(e.target);
    if (a.distanceTo(b) > 1e-6) g.add(cylinder(a, b, unit * (0.015 + 0.11 * e.strength / sMax), 0x6f86a8));
  }
  for (const n of graph.nodes) {
    const color = new THREE.Color(0x9a9a9a).lerp(new THREE.Color(TISSUE_COLOUR[n.tissue_type] ?? 0x777777), n.stress_factor);
    const m = sphere(at.get(n.id), unit * 0.17, color);
    m.userData.label = `${n.label}: auksyna ${fmt(n.auxin, 3)}`;
    g.add(m);
  }
  return g;
}
