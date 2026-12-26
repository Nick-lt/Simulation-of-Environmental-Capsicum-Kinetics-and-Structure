//! Transport inside one leaf blade.
//!
//! The blade is a graph of about a thousand tissue nodes: midrib, side veins, a vein
//! along the margin and the mesophyll between them. Every day
//!
//! 1. water flows from the petiole to the evaporating nodes (steady-state network),
//! 2. it carries N, P, K, Ca, Mg, Fe and residual salt, which each node takes up on the
//!    way; what is not taken up travels on,
//! 3. phloem brings nutrients to growing tissue and withdraws the mobile ones,
//! 4. solutes spread from cell to cell,
//! 5. pigments and cell death follow from the *local* nutrient contents and turgor.
//!
//! No symptom has a prescribed place. Where chlorosis or scorch appears follows from the
//! position of the veins and from the properties in `TRAITS`. See docs/MODEL.md.

use crate::crop::{CA, CRITICAL, FE, K, MG, MINIMAL, N, P, TARGET};
use std::sync::OnceLock;

// ── Geometry and water flow ─────────────────────────────────────────────────

/// Nodes along the blade length
const ROWS: usize = 56;
/// Length for which boundary layers are computed (m)
const TYPICAL_LENGTH: f64 = 0.10;

/// Half the blade width at t (0 = petiole, 1 = tip), relative to the length
fn half_width(t: f64) -> f64 {
    0.27 * (std::f64::consts::PI * t.powf(0.8)).sin()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tissue {
    Mesophyll,
    Midrib,
    SideVein,
    /// Fine vein that joins the ends of the side veins along the margin
    MarginVein,
}

#[derive(Debug, Clone, Copy)]
struct Link {
    to: u32,
    /// Share of the leaf's transpiration that flows along this link
    flow: f64,
}

pub struct Blade {
    /// Position along and across the blade, relative to its length
    pub position: Vec<[f64; 2]>,
    pub tissue: Vec<Tissue>,
    /// Row and column on the regular grid
    pub cell: Vec<[u16; 2]>,
    /// Share of the leaf's transpiration that evaporates at each node (sums to 1)
    pub evaporation: Vec<f64>,
    /// Fall of water potential from the petiole, relative to the mesophyll mean
    pub drop: Vec<f64>,
    /// Share of that mean fall that lies within the veins
    pub vein_resistance: f64,
    /// Nodes from the petiole downstream
    order: Vec<u32>,
    out: Vec<Vec<Link>>,
    /// Neighbours for cell-to-cell movement
    beside: Vec<Vec<u32>>,
}

/// The blade is the same for all leaves; only its size differs
pub fn blade() -> &'static Blade {
    static BLADE: OnceLock<Blade> = OnceLock::new();
    BLADE.get_or_init(Blade::build)
}

impl Blade {
    #[allow(clippy::len_without_is_empty)]
    pub fn len(&self) -> usize {
        self.position.len()
    }

    /// Distance of a node to the margin, relative to the blade length
    pub fn margin_distance(&self, i: usize) -> f64 {
        margin_distance(self.position[i])
    }

    /// Distance to the nearest midrib or side vein node, relative to the blade length
    pub fn vein_distance(&self, i: usize) -> f64 {
        let p = self.position[i];
        (0..self.len())
            .filter(|&j| matches!(self.tissue[j], Tissue::Midrib | Tissue::SideVein))
            .map(|j| (self.position[j][0] - p[0]).hypot(self.position[j][1] - p[1]))
            .fold(f64::INFINITY, f64::min)
    }

    fn build() -> Blade {
        let h = 1.0 / ROWS as f64;
        let half = (0.27 / h).ceil() as i32;
        let columns = (2 * half + 1) as usize;
        let mut index = vec![vec![None; columns]; ROWS];
        let (mut position, mut cell) = (vec![], vec![]);
        for (row, line) in index.iter_mut().enumerate() {
            let t = (row as f64 + 0.5) * h;
            for (column, slot) in line.iter_mut().enumerate() {
                let x = (column as i32 - half) as f64 * h;
                if x == 0.0 || x.abs() < half_width(t) {
                    *slot = Some(position.len());
                    position.push([t, x]);
                    cell.push([row as u16, column as u16]);
                }
            }
        }
        let n = position.len();
        let at = |t: f64, x: f64| -> Option<usize> {
            let (row, column) = ((t / h).floor(), (x / h).round() as i32 + half);
            if row < 0.0 || row >= ROWS as f64 || column < 0 || column >= columns as i32 {
                return None;
            }
            index[row as usize][column as usize]
        };

        // Conductances relative to one mesophyll link (which includes the finest veins)
        let mut tissue = vec![Tissue::Mesophyll; n];
        let mut links: std::collections::BTreeMap<(usize, usize), f64> = Default::default();
        let mut connect = |a: usize, b: usize, g: f64| {
            if a != b {
                let old = links.entry((a.min(b), a.max(b))).or_insert(0.0);
                *old = old.max(g);
            }
        };
        let mut beside = vec![vec![]; n];
        for (i, &[row, column]) in cell.iter().enumerate() {
            for (dr, dc) in [(1, 0), (0, 1)] {
                let j = index.get(row as usize + dr).and_then(|l| l.get(column as usize + dc)).copied().flatten();
                if let Some(j) = j {
                    connect(i, j, 1.0);
                    beside[i].push(j as u32);
                    beside[j].push(i as u32);
                }
            }
        }
        // Margin vein: neighbouring nodes that both lie on the edge of the blade
        for i in 0..n {
            if beside[i].len() < 4 && position[i][1] != 0.0 {
                tissue[i] = Tissue::MarginVein;
            }
        }
        for i in 0..n {
            for j in i + 1..n {
                let near = |k: usize| (cell[i][k] as i32 - cell[j][k] as i32).abs() <= 1;
                if tissue[i] == Tissue::MarginVein && tissue[j] == Tissue::MarginVein && near(0) && near(1) {
                    connect(i, j, 3.0);
                }
            }
        }
        // Side veins bend towards the tip. The lowest two leave the midrib as a pair, the
        // others alternately.
        let starts = |first: f64| (0..8).map(move |k| if k == 0 { 0.01 } else { first + 0.11 * k as f64 });
        for (side, first) in [(1.0, 0.0), (-1.0, 0.055)] {
            for start in starts(first) {
                let mut last = at(start, 0.0).expect("the midrib spans the blade");
                for step in 1..=200 {
                    let across = step as f64 / 200.0;
                    let t = start + 0.22 * across;
                    if t >= 1.0 {
                        break;
                    }
                    let Some(node) = at(t, side * across * half_width(t)) else { break };
                    if node != last {
                        connect(last, node, 900.0 * (1.0 - 0.8 * across));
                        if tissue[node] == Tissue::Mesophyll && position[node][1] != 0.0 {
                            tissue[node] = Tissue::SideVein;
                        }
                        last = node;
                    }
                }
            }
        }
        let midrib: Vec<usize> = (0..ROWS).filter_map(|r| index[r][half as usize]).collect();
        for w in midrib.windows(2) {
            connect(w[0], w[1], 15000.0 * (1.0 - 0.95 * position[w[0]][0]).powi(3));
        }
        for &i in &midrib {
            tissue[i] = Tissue::Midrib;
        }

        // Evaporation: stomata in series with a boundary layer that thickens with the
        // distance from the edge (δ = 4 mm · √(l/u), Nobel)
        let mut evaporation: Vec<f64> = (0..n)
            .map(|i| {
                let l = (margin_distance(position[i]) + 0.25 * h) * TYPICAL_LENGTH;
                let boundary = 4e-3 * (l / 0.3f64).sqrt() / 2.4e-5;
                1.0 / (200.0 + boundary)
            })
            .collect();
        let total: f64 = evaporation.iter().sum();
        evaporation.iter_mut().for_each(|e| *e /= total);

        // Steady state: at each node inflow = outflow + evaporation; petiole fixed at 0
        let petiole = midrib[0];
        let mut around: Vec<Vec<(usize, f64)>> = vec![vec![]; n];
        for (&(a, b), &g) in &links {
            around[a].push((b, g));
            around[b].push((a, g));
        }
        let mut fall = vec![0.0f64; n];
        for _ in 0..20_000 {
            let mut change = 0.0f64;
            for i in 0..n {
                if i == petiole {
                    continue;
                }
                let g: f64 = around[i].iter().map(|l| l.1).sum();
                let inflow: f64 = around[i].iter().map(|&(j, g)| g * fall[j]).sum();
                let next = fall[i] + 1.9 * ((inflow + evaporation[i]) / g - fall[i]);
                change = change.max((next - fall[i]).abs());
                fall[i] = next;
            }
            if change < 1e-13 {
                break;
            }
        }

        let mut order: Vec<u32> = (0..n as u32).collect();
        order.sort_by(|&a, &b| fall[a as usize].total_cmp(&fall[b as usize]));
        let out = (0..n)
            .map(|i| {
                let downstream = around[i].iter().filter(|&&(j, _)| fall[j] > fall[i]);
                downstream.map(|&(j, g)| Link { to: j as u32, flow: g * (fall[j] - fall[i]) }).collect()
            })
            .collect();
        let mean = |pick: &dyn Fn(usize) -> bool| {
            let chosen: Vec<f64> = (0..n).filter(|&i| pick(i)).map(|i| fall[i]).collect();
            chosen.iter().sum::<f64>() / chosen.len() as f64
        };
        let mesophyll = mean(&|i| tissue[i] == Tissue::Mesophyll);
        let vein_resistance = mean(&|i| tissue[i] == Tissue::SideVein) / mesophyll;
        let drop = fall.iter().map(|f| f / mesophyll).collect();
        Blade { position, tissue, cell, evaporation, drop, vein_resistance, order, out, beside }
    }
}

fn margin_distance([t, x]: [f64; 2]) -> f64 {
    (0..=200)
        .map(|k| {
            let u = k as f64 / 200.0;
            (u - t).hypot(half_width(u) - x.abs())
        })
        .fold(f64::INFINITY, f64::min)
}

// ── Solutes ─────────────────────────────────────────────────────────────────

/// How a solute behaves inside the blade
#[derive(Debug, Clone, Copy)]
pub struct Trait {
    /// Uptake from the sap relative to that of water. Above 1 the sap runs out of the
    /// solute on its way, below 1 it grows more concentrated.
    pub affinity: f64,
    /// Preference for leaving the vein (1 = like water): below 1 the vein sheath holds the
    /// solute back, above 1 the walls along the vein withdraw it from the sap
    pub unloading: f64,
    /// Cell-to-cell diffusivity (m²/s): free diffusion × 0.05 for cytoplasm and
    /// plasmodesmata × the share of the element that is dissolved
    pub spread: f64,
}

const fn t(affinity: f64, unloading: f64, spread: f64) -> Trait {
    Trait { affinity, unloading, spread }
}

/// N, P, K, Ca, Mg, Fe and residual salt, which is mostly held back by the vein sheath
/// and by the cells
pub const TRAITS: [Trait; 7] = [
    t(1.0, 1.0, 1.5e-11),
    t(1.5, 1.0, 2.4e-11),
    t(1.5, 1.5, 9.0e-11),
    // Ca exchanges with the fixed charges of the vessel walls: the sap loses it on its way
    // along the veins, and the tissue at their ends gets the least
    t(1.5, 2.5, 0.0),
    t(3.0, 1.0, 0.3e-11),
    t(4.0, 1.0, 0.05e-11),
    t(0.6, 0.6, 5.0e-11),
];
const SALT: usize = 6;

/// Uptake stops at this multiple of the target content
const FULL: f64 = 1.4;
/// Share of the evaporating water whose solutes stay in the walls whatever the demand
const RESIDUE: f64 = 0.1;

/// Ca of growing tissue (mg/g) below which walls and membranes start to fail, and at which
/// all cells die. In enclosed lettuce leaves necrosis began at about 0.4 (Barta & Tibbitts
/// 2000).
const WALL_CA: (f64, f64) = (1.3, 0.3);

/// Fresh leaf: g water per g dry matter, and the share of it outside the cells
const LEAF_WATER: f64 = 5.5;
const APOPLAST: f64 = 0.1;
/// Salt that the vacuoles can store (mmol per L of cell water)
const VACUOLE: f64 = 200.0;
/// RT at 25 °C (MPa per mol/L)
const RT: f64 = 2.48;

/// Conditions of one leaf on one day, per g of its dry matter
#[derive(Debug, Clone, Copy)]
pub struct LeafDay {
    /// Dry mass (g)
    pub mass: f64,
    /// Dry mass today relative to yesterday
    pub growth: f64,
    /// Still expanding
    pub expanding: bool,
    /// Blade length (m)
    pub length: f64,
    /// Transpiration (L/g)
    pub water: f64,
    /// Brought by the sap: N, P, K, Ca, Mg, Fe (mg/g) and salt (mmol/g)
    pub sap: [f64; 6],
    pub salt: f64,
    /// Brought (+) or withdrawn (-) by the phloem (mg/g)
    pub phloem: [f64; 6],
    /// Water potential in the petiole and its mean fall across the blade (MPa)
    pub potential: f64,
    pub fall: f64,
    /// The part of `potential` lost to dry soil or suffocated roots, and to salty soil
    pub loss_water: f64,
    pub loss_salt: f64,
}

/// State of the tissue nodes of one leaf
#[derive(Debug, Clone)]
pub struct Leaf {
    /// N, P, K, Ca, Mg, Fe (mg/g)
    pub content: [Vec<f64>; 6],
    /// Salt in the cells (mmol/L)
    pub vacuole: Vec<f64>,
    /// Salt in the walls (mmol/L)
    pub apoplast: Vec<f64>,
    pub turgor: Vec<f64>,
    /// Pigments relative to a healthy leaf
    pub chlorophyll: Vec<f64>,
    pub carotenoids: Vec<f64>,
    /// Red pigment that builds up when sugars pile up for lack of P
    pub anthocyanin: Vec<f64>,
    /// Dead tissue (0-1) by cause, see `Cause`
    pub dead: [Vec<f64>; 4],
    /// Present lack of turgor or wall calcium by cause (0-1)
    strain: [Vec<f64>; 4],
}

/// Causes of water stress and cell death
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cause {
    Potassium,
    Salt,
    Drought,
    Calcium,
}

/// 0 at the minimal, 1 at the critical content
fn sufficiency(content: f64, i: usize) -> f64 {
    ((content - MINIMAL[i]) / (CRITICAL[i] - MINIMAL[i])).clamp(0.0, 1.0)
}

/// Yellow pigments outlast chlorophyll unless iron is lacking as well
fn carotenoids(f_n: f64, f_fe: f64) -> f64 {
    0.3 + 0.7 * f_fe * f_n.sqrt()
}

/// Contents of well-supplied young tissue (mg/g). Ca is still low: it comes with
/// transpiration.
pub const YOUNG: [f64; 6] = [TARGET[N], TARGET[P], TARGET[K], 12.0, TARGET[MG], TARGET[FE]];

impl Leaf {
    /// Tissue with the same contents (mg/g) everywhere, and the pigments that go with them
    pub fn new(content: [f64; 6]) -> Leaf {
        let n = blade().len();
        let [f_n, _, _, _, f_mg, f_fe]: [f64; 6] = std::array::from_fn(|i| sufficiency(content[i], i));
        Leaf {
            content: content.map(|x| vec![x; n]),
            vacuole: vec![0.0; n],
            apoplast: vec![0.0; n],
            turgor: vec![0.5; n],
            chlorophyll: vec![f_n * f_mg * f_fe; n],
            carotenoids: vec![carotenoids(f_n, f_fe); n],
            anthocyanin: vec![0.0; n],
            dead: std::array::from_fn(|_| vec![0.0; n]),
            strain: std::array::from_fn(|_| vec![0.0; n]),
        }
    }

    pub fn mean(&self, i: usize) -> f64 {
        self.content[i].iter().sum::<f64>() / self.content[i].len() as f64
    }

    pub fn dead_total(&self, node: usize) -> f64 {
        1.0 - self.dead.iter().map(|d| 1.0 - d[node]).product::<f64>()
    }

    pub fn step(&mut self, day: &LeafDay) {
        self.step_with(day, &TRAITS);
    }

    fn step_with(&mut self, day: &LeafDay, traits: &[Trait; 7]) {
        let b = blade();
        let n = b.len();

        // Growth dilutes what is there
        for x in self.content.iter_mut().chain([&mut self.vacuole, &mut self.apoplast]) {
            x.iter_mut().for_each(|v| *v /= day.growth);
        }

        let (mut passing, mut demand) = (vec![0.0; n], vec![1.0; n]);
        for i in 0..6 {
            // Cells cannot refuse Ca; they lock it away as oxalate
            let bound = i == CA;
            let content = &mut self.content[i];
            for (d, x) in demand.iter_mut().zip(content.iter()) {
                *d = if bound { 1.0 } else { ((FULL * TARGET[i] - x) / ((FULL - 1.0) * TARGET[i])).clamp(0.0, 1.0) };
            }
            carry(b, &traits[i], &demand, day.sap[i], &mut passing, |node, deposit| content[node] += deposit * n as f64);
            phloem(content, day.phloem[i], TARGET[i], MINIMAL[i]);
            spread(b, content, traits[i].spread, day.length);
        }

        // Salt: cells store it until the vacuoles are full, the rest stays in the walls
        let inside = LEAF_WATER * (1.0 - APOPLAST) / 1000.0; // L/g
        let outside = LEAF_WATER * APOPLAST / 1000.0;
        let (vacuole, apoplast) = (&mut self.vacuole, &mut self.apoplast);
        demand.fill(1.0);
        carry(b, &traits[SALT], &demand, day.salt, &mut passing, |node, deposit| {
            let whole = apoplast[node] * outside + deposit * n as f64;
            let stored = (0.9 * whole).min(((VACUOLE - vacuole[node]) * inside).max(0.0));
            vacuole[node] += stored / inside;
            apoplast[node] = (whole - stored) / outside;
        });
        spread(b, apoplast, traits[SALT].spread, day.length);

        for x in 0..n {
            // Water relations. K⁺ with its anions is the main osmoticum; sugars and Na⁺
            // make up for a fifth of what is missing.
            let molar = |k: f64| RT * 2.0 * k / 39.1 / LEAF_WATER;
            let k_loss = 0.8 * molar((TARGET[K] - self.content[K][x]).max(0.0));
            let osmotic = 0.30 + molar(TARGET[K]) - k_loss + RT * 0.5 * self.vacuole[x] / 1000.0;
            let walls = RT * 2.0 * self.apoplast[x] / 1000.0;
            self.turgor[x] = day.potential - day.fall * b.drop[x] - walls + osmotic;

            // Failing turgor first speeds up senescence, near zero cells dry out
            let strain = ((0.20 - self.turgor[x]) / 0.25).clamp(0.0, 1.0);
            let dying = ((0.05 - self.turgor[x]) / 0.30).clamp(0.0, 1.0);
            // Cells differ in tolerance: a given stress kills a given share of them
            let more = 0.15 * (dying - self.dead_total(x)).max(0.0);
            let losses = [k_loss, walls + day.loss_salt, day.loss_water];
            let sum = losses.iter().sum::<f64>().max(1e-9);
            for cause in 0..3 {
                self.strain[cause][x] = strain * losses[cause] / sum;
                self.dead[cause][x] += more * losses[cause] / sum;
            }
            let wall = if day.expanding { ((WALL_CA.0 - self.content[CA][x]) / (WALL_CA.0 - WALL_CA.1)).clamp(0.0, 1.0) } else { 0.0 };
            self.strain[Cause::Calcium as usize][x] = wall;
            let dead = &mut self.dead[Cause::Calcium as usize][x];
            *dead += 0.2 * (wall - *dead).max(0.0);

            // Pigments turn over within about five days. Chlorophyll needs N, Mg and Fe
            // at different steps of its synthesis, so the shortages multiply.
            let [f_n, f_p, _, _, f_mg, f_fe]: [f64; 6] = std::array::from_fn(|i| sufficiency(self.content[i][x], i));
            let chl = &mut self.chlorophyll[x];
            *chl += 0.2 * (f_n * f_mg * f_fe - *chl) - 0.3 * strain * *chl;
            *chl = chl.max(0.0);
            self.carotenoids[x] += 0.2 * (carotenoids(f_n, f_fe) - self.carotenoids[x]);
            self.anthocyanin[x] += 0.2 * (1.0 - f_p - self.anthocyanin[x]);
        }
    }

    /// What an observer would note about the whole leaf
    pub fn signs(&self) -> Signs {
        let n = blade().len();
        // Damage limited to a margin counts too, so the worst quarter of the blade decides
        let worst = |f: &dyn Fn(usize) -> f64| {
            let mut v: Vec<f64> = (0..n).map(f).collect();
            v.sort_by(|a, b| b.total_cmp(a));
            v[..n / 4].iter().sum::<f64>() / (n / 4) as f64
        };
        let lack = |i: usize| worst(&|x| 1.0 - sufficiency(self.content[i][x], i));
        let harm = |c: Cause| worst(&|x| (self.dead[c as usize][x] + 0.6 * self.strain[c as usize][x]).min(1.0));
        Signs {
            lack: [lack(N), lack(P), harm(Cause::Potassium), harm(Cause::Calcium), lack(MG), lack(FE)],
            salt: harm(Cause::Salt),
            drought: worst(&|x| self.dead[Cause::Drought as usize][x]),
            wilting: self.strain[Cause::Drought as usize].iter().sum::<f64>() / n as f64,
        }
    }
}

/// Strength (0-1) of each kind of damage to one leaf
#[derive(Debug, Clone, Copy)]
pub struct Signs {
    /// N, P, K, Ca, Mg, Fe; K and Ca by the tissue they kill, the others by content
    pub lack: [f64; 6],
    pub salt: f64,
    /// Tissue killed by lack of water
    pub drought: f64,
    /// Present loss of turgor for lack of water
    pub wilting: f64,
}

/// Textbook cases: a leaf that lacks one thing only, for the pictures beside the symptoms
/// and for tests. N, P, K and Mg fade from a grown leaf, Ca and Fe are short while the
/// leaf expands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Case {
    Healthy,
    /// Index of the nutrient
    Lack(usize),
    Salt,
    Drought,
}

impl Case {
    fn leaf_day(self, day: u32) -> LeafDay {
        // Grown leaf of 45 g/m² that transpires 2 L/m² a day and exports what it gets
        let sap = [0.5, 0.05, 0.5, 0.4, 0.08, 0.0005];
        let mut d = LeafDay {
            mass: 0.2,
            growth: 1.0,
            expanding: false,
            length: 0.115,
            water: 0.044,
            sap,
            salt: 1e-4,
            phloem: [-0.5, -0.05, -0.5, 0.0, -0.08, 0.0],
            potential: -0.40,
            fall: 0.29,
            loss_water: 0.03,
            loss_salt: 0.04,
        };
        match self {
            Case::Healthy => {}
            Case::Lack(i @ (CA | FE)) => {
                if day <= 20 {
                    d.growth = 1.12;
                    d.expanding = true;
                    d.phloem = [4.3, 0.45, 4.5, 0.0, 0.7, 0.0];
                    d.sap[CA] = 0.9;
                    d.sap[FE] = 0.02;
                    d.sap[i] = if i == CA { 0.06 } else { 0.0025 };
                }
            }
            Case::Lack(i) => {
                // Loses in 35 days what separates a healthy from a starved leaf
                let left = 1.05 * MINIMAL[i] + 0.1 * (CRITICAL[i] - MINIMAL[i]);
                d.sap[i] *= 0.8;
                d.phloem[i] = -d.sap[i] - (TARGET[i] - left) / 35.0;
            }
            Case::Salt => {
                d.salt = 0.03;
                d.loss_salt = 0.3;
                d.potential = -0.6;
                d.fall = 0.25;
            }
            Case::Drought => {
                d.potential = -1.1;
                d.fall = 0.1;
                d.loss_water = 0.8;
            }
        }
        d
    }

    pub fn leaf(self, days: u32) -> Leaf {
        self.leaf_with(days, &TRAITS)
    }

    fn leaf_with(self, days: u32, traits: &[Trait; 7]) -> Leaf {
        let mut bud = YOUNG;
        if self == Case::Lack(CA) {
            bud[CA] = 2.5;
        }
        let mut leaf = Leaf::new(bud);
        (1..=days).for_each(|day| leaf.step_with(&self.leaf_day(day), traits));
        leaf
    }
}

/// Sends `amount` of a solute with the water from the petiole through the blade;
/// `deposit` receives what stays at each node. Everything that enters is deposited.
fn carry(b: &Blade, s: &Trait, demand: &[f64], amount: f64, passing: &mut [f64], mut deposit: impl FnMut(usize, f64)) {
    passing.fill(0.0);
    passing[b.order[0] as usize] = amount;
    for &node in &b.order {
        let node = node as usize;
        if passing[node] <= 0.0 {
            continue;
        }
        let vein = b.tissue[node] != Tissue::Mesophyll;
        let weight = |l: &Link| if vein && b.tissue[l.to as usize] == Tissue::Mesophyll { l.flow * s.unloading } else { l.flow };
        let onward: f64 = b.out[node].iter().map(weight).sum();
        let kept = b.evaporation[node] * (RESIDUE + s.affinity * demand[node]);
        let per_flow = passing[node] / (onward + kept);
        for l in &b.out[node] {
            passing[l.to as usize] += per_flow * weight(l);
        }
        deposit(node, per_flow * kept);
    }
}

/// Import goes where most is missing, export takes from what exceeds the minimum
fn phloem(content: &mut [f64], amount: f64, target: f64, minimal: f64) {
    if amount == 0.0 {
        return;
    }
    let n = content.len() as f64;
    let share = |x: f64| if amount > 0.0 { (1.2 * target - x).max(0.02 * target) } else { (x - 0.8 * minimal).max(0.0) };
    let total: f64 = content.iter().map(|&x| share(x)).sum();
    if total > 0.0 {
        // (an export larger than what is available would leave negative contents)
        let factor = (amount * n / total).max(-1.0);
        content.iter_mut().for_each(|x| *x += factor * share(*x));
    }
}

/// Diffusion between neighbouring nodes over one day
fn spread(b: &Blade, content: &mut [f64], diffusivity: f64, length: f64) {
    // In small leaves everything mixes within a day; the cap only limits computing time
    let whole = (diffusivity * 86_400.0 / (length / ROWS as f64).powi(2)).min(3.0);
    if whole <= 0.0 {
        return;
    }
    let steps = (whole / 0.2).ceil();
    let rate = whole / steps;
    let mut change = vec![0.0; content.len()];
    for _ in 0..steps as usize {
        for (i, beside) in b.beside.iter().enumerate() {
            change[i] = rate * beside.iter().map(|&j| content[j as usize] - content[i]).sum::<f64>();
        }
        content.iter_mut().zip(&change).for_each(|(x, d)| *x += d);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Mean of a field over the mesophyll nodes that `pick` selects
    fn mean(field: &[f64], pick: impl Fn(usize) -> bool) -> f64 {
        let b = blade();
        let v: Vec<f64> = (0..b.len()).filter(|&i| b.tissue[i] != Tissue::Midrib && pick(i)).map(|i| field[i]).collect();
        assert!(v.len() > 20, "group too small");
        v.iter().sum::<f64>() / v.len() as f64
    }

    /// Mean beside the veins minus mean in the middle of the fields between them
    fn vein_contrast(field: &[f64]) -> f64 {
        let b = blade();
        let distance: Vec<f64> = (0..b.len()).map(|i| b.vein_distance(i)).collect();
        mean(field, |i| distance[i] < 0.01) - mean(field, |i| distance[i] > 0.03)
    }

    /// Mean along the margin minus mean in the centre
    fn margin_contrast(field: &[f64]) -> f64 {
        let b = blade();
        let distance: Vec<f64> = (0..b.len()).map(|i| b.margin_distance(i)).collect();
        mean(field, |i| distance[i] < 0.03) - mean(field, |i| distance[i] > 0.12)
    }

    fn dead(leaf: &Leaf) -> Vec<f64> {
        (0..blade().len()).map(|i| leaf.dead_total(i)).collect()
    }

    #[test]
    fn water_is_conserved_and_reaches_every_node() {
        let b = blade();
        let mut inflow = vec![0.0; b.len()];
        inflow[b.order[0] as usize] = 1.0;
        for links in &b.out {
            links.iter().for_each(|l| inflow[l.to as usize] += l.flow);
        }
        for i in 0..b.len() {
            let left = b.out[i].iter().map(|l| l.flow).sum::<f64>() + b.evaporation[i];
            assert!((inflow[i] - left).abs() < 1e-7, "node {i}: {} in, {left} out", inflow[i]);
        }
        // Published shares of the resistance inside the veins: 12-74%
        assert!((0.12..0.74).contains(&b.vein_resistance), "{}", b.vein_resistance);
    }

    #[test]
    fn solutes_are_conserved() {
        for case in [Case::Healthy, Case::Lack(K), Case::Lack(MG), Case::Lack(FE), Case::Salt] {
            let (mut leaf, day) = (Leaf::new(YOUNG), case.leaf_day(5));
            let before: Vec<f64> = (0..6).map(|i| leaf.mean(i)).collect();
            leaf.step(&day);
            for i in 0..6 {
                let expected = before[i] / day.growth + day.sap[i] + day.phloem[i];
                assert!((leaf.mean(i) - expected).abs() < 1e-6 * expected, "{case:?} {i}: {} {expected}", leaf.mean(i));
            }
            let n = leaf.vacuole.len() as f64;
            let salt = leaf.vacuole.iter().zip(&leaf.apoplast).map(|(v, a)| v * (1.0 - APOPLAST) + a * APOPLAST).sum::<f64>() / n * LEAF_WATER / 1000.0;
            assert!((salt - day.salt).abs() < 1e-9);
        }
    }

    #[test]
    fn healthy_leaf_stays_green() {
        let leaf = Case::Healthy.leaf(60);
        assert!(leaf.chlorophyll.iter().all(|&c| c > 0.95));
        assert!(dead(&leaf).iter().all(|&d| d < 0.01));
    }

    #[test]
    fn patterns_emerge_from_transport() {
        // N: the whole blade fades, veins included
        let n = Case::Lack(N).leaf(35).chlorophyll;
        assert!(mean(&n, |_| true) < 0.5 && vein_contrast(&n).abs() < 0.05 && margin_contrast(&n).abs() < 0.05);
        // Fe and Mg: green along the veins, sharper for Fe
        let fe = vein_contrast(&Case::Lack(FE).leaf(35).chlorophyll);
        let mg = vein_contrast(&Case::Lack(MG).leaf(30).chlorophyll);
        assert!(fe > 0.3 && mg > 0.05 && fe > mg, "{fe} {mg}");
        // Salt: scorched margin, sound centre
        let salt = dead(&Case::Salt.leaf(30));
        assert!(margin_contrast(&salt) > 0.5);
        // Ca: young leaves die back from tip and margin. In lettuce the tip held 0.3 mg/g
        // when the whole tissue held 0.7 (Barta & Tibbitts 2000).
        let ca = Case::Lack(CA).leaf(25);
        let tip = mean(&ca.content[CA], |i| blade().position[i][0] > 0.85) / ca.mean(CA);
        assert!((0.3..0.6).contains(&tip), "{tip}");
        assert!(margin_contrast(&dead(&ca)) > 0.3, "{}", margin_contrast(&dead(&ca)));
        // K: necrosis towards the tip and between the veins, the base survives
        let k = dead(&Case::Lack(K).leaf(35));
        let along = |lo: f64, hi: f64| mean(&k, |i| (lo..hi).contains(&blade().position[i][0]));
        assert!(along(0.75, 1.0) > along(0.0, 0.25) + 0.2 && vein_contrast(&k) < -0.05);
    }

    #[test]
    fn patterns_vanish_with_their_mechanism() {
        // Iron as mobile as potassium: no green veins
        let mut mobile = TRAITS;
        mobile[FE].spread = 100.0 * TRAITS[K].spread;
        let fe = |traits| vein_contrast(&Case::Lack(FE).leaf_with(35, traits).chlorophyll);
        assert!(fe(&mobile) < 0.3 * fe(&TRAITS), "{} {}", fe(&mobile), fe(&TRAITS));
        // Ca carried like water, without exchange on the vessel walls: the margin gets its share
        let mut free = TRAITS;
        free[CA] = t(1.0, 1.0, 0.0);
        let ca = |traits| -margin_contrast(&Case::Lack(CA).leaf_with(25, traits).content[CA]);
        assert!(ca(&free) < 0.2 * ca(&TRAITS), "{} {}", ca(&free), ca(&TRAITS));
        // Salt taken up along with the water: no accumulation at the ends of the stream
        let mut absorbed = TRAITS;
        absorbed[SALT] = t(1.0, 1.0, 0.0);
        let salt = |traits| margin_contrast(&Case::Salt.leaf_with(30, traits).apoplast);
        assert!(salt(&absorbed) < 0.3 * salt(&TRAITS), "{} {}", salt(&absorbed), salt(&TRAITS));
    }

    #[test]
    fn shortages_multiply_in_the_same_spot() {
        // N and Fe short at once: paler than with either alone
        let green = |leaf: &Leaf| mean(&leaf.chlorophyll, |_| true);
        let (mut both, mut iron) = (Case::Lack(N).leaf(35), Leaf::new(YOUNG));
        let nitrogen = green(&both);
        for leaf in [&mut both, &mut iron] {
            leaf.content[FE].fill(0.03);
            (0..20).for_each(|_| leaf.step(&Case::Healthy.leaf_day(1)));
        }
        assert!(green(&both) < 0.8 * nitrogen.min(green(&iron)), "{} {nitrogen} {}", green(&both), green(&iron));
    }
}
