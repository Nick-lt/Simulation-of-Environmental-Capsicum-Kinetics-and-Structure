//! Architecture of the simulated crop: expands one day of the cultivation model into
//! a `PlantGraph` (roots, stem, forks, leaves, fruits) with organ-level health, and
//! runs the auxin model on it so that vascular strands reflect the plant's condition.
//!
//! Leaves and their damage come from the canopy and blade models (`canopy.rs`, `blade.rs`).

use crate::blade::Leaf;
use crate::canopy::Canopy;
use crate::crop::*;
use crate::diagnosis::Symptom;
use crate::feedback::FeedbackFunction;
use crate::roots::{Harm, RootDay};
use crate::graph::{NutrientState, OrganStage, PlantGraph, SimulationParams, TissueNode, TissueType, TransportEdge};
use crate::simulation::run_simulation_inplace;
use crate::stress::{update_stress_factors, StressThresholds};
use petgraph::graph::NodeIndex;
use serde::Serialize;

#[derive(Debug, Clone, Copy, Serialize)]
pub struct Damage {
    pub symptom: Symptom,
    /// 0 (none) to 1 (fully developed)
    pub strength: f64,
}

/// Appearance of one organ, aligned with the node of the same index
#[derive(Debug, Clone, Serialize)]
pub struct OrganView {
    /// 1 = healthy, 0 = heavily damaged
    pub health: f64,
    /// Strongest symptom
    pub symptom: Option<Symptom>,
    /// All visible symptoms, strongest first; several deficiencies may overlap
    pub damage: Vec<Damage>,
    /// Leaf or fruit length (cm), 0 for other organs
    pub size_cm: f64,
    /// Fruit width (cm), 0 for other organs
    pub width_cm: f64,
    /// Number of the leaf in the canopy, oldest = 0
    #[serde(skip_serializing_if = "Option::is_none")]
    pub leaf: Option<usize>,
    /// Colours of the blade, see `tissue_code`
    #[serde(skip_serializing_if = "String::is_empty")]
    pub tissue: String,
}

/// Nodes on the main stem before the first fork
const MAIN_NODES: usize = 9;
const MAX_FRUITS: usize = 36;
const GOLDEN_ANGLE: f64 = 2.399_963;

/// Plant at harvest
pub fn at_harvest(c: &Cultivation, r: &CropResult) -> (PlantGraph, Vec<OrganView>) {
    let canopy = Canopy::new(c, &r.days);
    let leaves = canopy.grow(&[r.last().day]).remove(0);
    build(c, r.last(), &canopy, &leaves, r.ber_share)
}

/// Plant on one day, with the `leaves` that `canopy` had grown by then
pub fn build(c: &Cultivation, day: &Day, canopy: &Canopy, leaves: &[Leaf], ber_share: f64) -> (PlantGraph, Vec<OrganView>) {
    let params = SimulationParams::default_canalization().with_dt(0.02).with_total_time(10.0);
    let mut b = Builder { g: PlantGraph::new(params), views: vec![] };

    let (fruit_g, fruit_cm, fruit_width) = match c.plant.kind {
        PepperType::Bell => (160.0, 9.0, 7.5),
        PepperType::AnnuumChili => (15.0, 8.0, 2.0),
        PepperType::Chinense => (10.0, 4.0, 3.0),
        PepperType::Baccatum => (12.0, 6.0, 3.0),
        PepperType::Frutescens => (2.0, 3.0, 0.8),
    };
    // Internodes stretch in weak light and shorten when the plant is starved
    let etiolation = (1.0 + (12.0 - c.light.dli()).max(0.0) / 12.0).min(1.8);
    let (stem_internode, crown_internode) = (3.2 * etiolation, 8.0 * etiolation);

    // Roots
    let depth = (c.medium.volume_l.cbrt() * 9.0).min(4.0 + day.vegetative_g * 0.4);
    let collar = b.organ("szyjka", TissueType::Root, [0.0, 0.0, 0.0], 1.0, vec![], 0.0);
    for i in 0..5 {
        let a = i as f64 * GOLDEN_ANGLE;
        let r = if i == 0 { 0.0 } else { depth * 0.6 };
        let mid = b.organ("korzeń", TissueType::Root, [r * 0.4 * a.cos(), r * 0.4 * a.sin(), -depth * 0.5], day.root_factor, vec![], 0.0);
        let tip = b.organ("korzeń", TissueType::Root, [r * a.cos(), r * a.sin(), -depth], day.root_factor, vec![], 0.0);
        b.link(collar, mid);
        b.link(mid, tip);
    }

    // Shoot: a straight stem, then a fork at every node, oldest nodes first
    let mut tips: std::collections::VecDeque<(NodeIndex, [f64; 3], usize)> = [(collar, [0.0, 0.0, 1.0], 0)].into();
    let mut forks = vec![];
    for (rank, leaf) in leaves.iter().enumerate() {
        let (below, dir, order) = tips.pop_front().expect("every node leaves at least one tip");
        let p = b.g.graph[below].position;
        let len = if order == 0 { stem_internode } else { crown_internode * 0.85f64.powi(order as i32 - 1) };
        let today = canopy.leaves[rank].on(day.day);
        let node = b.organ("węzeł", TissueType::Internode, [0, 1, 2].map(|k| p[k] + dir[k] * len), 1.0, vec![], 0.0);
        b.g.graph[node].branch_order = order;
        b.link(node, below);

        let azimuth = rank as f64 * GOLDEN_ANGLE;
        let damage = leaf_damage(day, leaf);
        let droop = -0.6 * (1.0 - day.water_factor * day.root_factor) + 0.25;
        let q = b.g.graph[node].position;
        let size = today.length * 100.0;
        let organ = b.organ(
            &format!("liść {}", rank + 1),
            TissueType::LeafPrimordium,
            [q[0] + azimuth.cos() * size * 0.6, q[1] + azimuth.sin() * size * 0.6, q[2] + droop * size * 0.6],
            damage.iter().map(|d| 1.0 - d.strength).product(),
            damage,
            size,
        );
        let view = &mut b.views[organ.index()];
        view.leaf = Some(rank);
        view.tissue = tissue_code(leaf);
        let l = &mut b.g.graph[organ];
        l.leaf_area = 1.0;
        l.stage = if today.expanding { OrganStage::Expanding } else { OrganStage::Mature };
        l.production_rate = if today.expanding { 0.3 } else { 0.05 };
        b.link(organ, node);

        if rank + 1 < MAIN_NODES {
            tips.push_back((node, dir, order));
        } else {
            forks.push(node);
            let (sa, ca) = 0.55f64.sin_cos();
            for turn in [0.0, std::f64::consts::PI] {
                let a = azimuth + 1.3 + turn;
                let d = [dir[0] * ca + a.cos() * sa, dir[1] * ca + a.sin() * sa, dir[2] * ca + 0.15];
                let n = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
                tips.push_back((node, d.map(|x| x / n), order + 1));
            }
        }
    }
    // Growing points on the tips that are left, youngest last
    for (below, dir, order) in tips.into_iter().take(16) {
        let p = b.g.graph[below].position;
        let m = b.organ("stożek wzrostu", TissueType::Meristem, [0, 1, 2].map(|k| p[k] + dir[k] * 0.8), 1.0, vec![], 0.0);
        b.g.graph[m].branch_order = order;
        b.link(m, below);
    }

    // Fruits hang in the forks, one per node; the first ones are the oldest
    let count = (day.fruit_fresh_g / fruit_g).ceil() as usize;
    let shown = count.min(forks.len()).min(MAX_FRUITS);
    let rotten = (shown as f64 * ber_share).round() as usize;
    for (i, &fork) in forks.iter().take(shown).enumerate() {
        // spread affected fruits evenly
        let ber = rotten > 0 && (i * rotten) % shown < rotten;
        let size = fruit_cm * if count > 0 && i + 1 == shown { 0.6 } else { 1.0 };
        let p = b.g.graph[fork].position;
        let a = i as f64 * GOLDEN_ANGLE;
        let fruit = b.organ(
            &format!("owoc {}", i + 1),
            TissueType::Fruit,
            [p[0] + 0.8 * a.cos(), p[1] + 0.8 * a.sin(), p[2] - 0.8 - size * 0.5],
            if ber { 0.2 } else { 1.0 },
            // Lesions widen with time, so the oldest fruits look worst
            if ber { vec![Damage { symptom: Symptom::BlossomEndRot, strength: 1.0 - 0.6 * i as f64 / shown as f64 }] } else { vec![] },
            size,
        );
        b.views[fruit.index()].width_cm = fruit_width * size / fruit_cm;
        b.link(fruit, fork);
    }

    // Relative levels of the structural model: 2.0 = sufficient, 0.5 = severe
    let level = |i: usize| 0.5 + 1.5 * day.nutrient_factor[i];
    let views = &b.views;
    for (node, view) in b.g.graph.node_weights_mut().zip(views) {
        node.nutrients = NutrientState {
            nitrogen: level(N),
            phosphorus: level(P),
            potassium: level(K),
            calcium: if node.tissue_type == TissueType::Fruit { 0.5 + 1.5 * view.health } else { level(CA) },
            iron: level(FE),
            manganese: 0.0,
        };
    }
    update_stress_factors(&mut b.g, &StressThresholds::default());
    run_simulation_inplace(&mut b.g, FeedbackFunction::default());
    (b.g, b.views)
}

struct Builder {
    g: PlantGraph,
    views: Vec<OrganView>,
}

impl Builder {
    fn organ(&mut self, label: &str, t: TissueType, p: [f64; 3], health: f64, damage: Vec<Damage>, size_cm: f64) -> NodeIndex {
        self.views.push(OrganView { health, symptom: damage.first().map(|d| d.symptom), damage, size_cm, width_cm: 0.0, leaf: None, tissue: String::new() });
        self.g.add_node(TissueNode::new(label, t, p).with_auxin(0.1))
    }

    fn link(&mut self, upper: NodeIndex, lower: NodeIndex) {
        let (p, q) = (self.g.graph[upper].position, self.g.graph[lower].position);
        let d = (0..3).map(|k| (p[k] - q[k]).powi(2)).sum::<f64>().sqrt();
        self.g.add_edge(upper, lower, TransportEdge::new(d));
        self.g.add_edge(lower, upper, TransportEdge::new(d).with_transporter(0.01));
    }
}

/// Damage weaker than this is not visible
pub const VISIBLE: f64 = 0.15;

/// Everything that can be seen on a leaf, strongest first
pub fn leaf_damage(day: &Day, leaf: &Leaf) -> Vec<Damage> {
    let s = leaf.signs();
    let wet = day.water_mean > 1.0 || day.water_mean > 0.6 && day.roots.dead[Harm::Suffocation as usize] > 0.05;
    // Roots without oxygen also make leaves droop through ethylene, at full turgor
    let droop = if wet { 0.8 * (1.0 - day.root_factor) } else { 0.0 };
    let damage = [
        (s.lack[N], Symptom::OldLeavesYellow),
        (s.lack[P], Symptom::PurpleLeaves),
        (s.lack[K], Symptom::OldLeafEdgesBurnt),
        (s.lack[MG], Symptom::OldLeavesInterveinal),
        (s.lack[CA], Symptom::YoungLeavesDeformed),
        (s.lack[FE], Symptom::YoungLeavesInterveinal),
        (s.salt, Symptom::LeafTipBurnSaltCrust),
        (s.drought, Symptom::DroughtScorch),
        (s.wilting.max(droop), if wet { Symptom::WiltingWetSoil } else { Symptom::Wilting }),
    ];
    let mut visible: Vec<Damage> = damage
        .into_iter()
        .filter(|&(strength, _)| strength >= VISIBLE)
        .map(|(strength, symptom)| Damage { symptom, strength: strength.min(1.0) })
        .collect();
    visible.sort_by(|a, b| b.strength.total_cmp(&a.strength));
    visible
}

/// What the roots look like when the plant is taken out of its pot, strongest first
pub fn root_damage(roots: &RootDay, open: bool) -> Vec<Damage> {
    let ramp = |x: f64, a: f64, b: f64| ((x - a) / (b - a)).clamp(0.0, 1.0);
    let dead = |h: Harm| 1.4 * roots.dead[h as usize];
    let damage = [
        (dead(Harm::Suffocation), Symptom::RootsRotten),
        (dead(Harm::Drought), Symptom::RootsDry),
        (dead(Harm::Salt) + dead(Harm::Acid), Symptom::RootsBurnt),
        (if open { 0.0 } else { ramp(roots.density, 1.0, 2.2) * ramp(roots.at_wall, 0.2, 0.45) }, Symptom::RootBound),
        (if open || roots.live_g < 1.0 { 0.0 } else { ramp(roots.lower_half, 0.15, 0.0) }, Symptom::RootsShallow),
    ];
    let mut visible: Vec<Damage> =
        damage.into_iter().filter(|d| d.0 >= VISIBLE).map(|(strength, symptom)| Damage { symptom, strength: strength.min(1.0) }).collect();
    visible.sort_by(|a, b| b.strength.total_cmp(&a.strength));
    visible
}

/// Colours of a blade: chlorophyll, carotenoids, anthocyanin and dead tissue, each as one
/// hexadecimal digit per node (f = as much as a healthy leaf, or 100%)
pub fn tissue_code(leaf: &Leaf) -> String {
    let n = leaf.chlorophyll.len();
    let digit = |x: f64| char::from_digit((x.clamp(0.0, 1.0) * 15.0).round() as u32, 16).expect("0-15");
    let pigments = [&leaf.chlorophyll, &leaf.carotenoids, &leaf.anthocyanin];
    pigments.iter().flat_map(|p| p.iter().map(|&x| digit(x))).chain((0..n).map(|i| digit(leaf.dead_total(i)))).collect()
}
