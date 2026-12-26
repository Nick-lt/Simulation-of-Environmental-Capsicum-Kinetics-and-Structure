//! Architecture of the simulated crop: expands one day of the cultivation model into
//! a `PlantGraph` (roots, stem, forks, leaves, fruits) with organ-level health, and
//! runs the auxin model on it so that vascular strands reflect the plant's condition.
//!
//! Which organ shows a deficiency follows from nutrient mobility: N, P, K and Mg are
//! moved out of old leaves; Ca and Fe are not, so each leaf keeps what was available
//! while it expanded.

use crate::crop::*;
use crate::diagnosis::Symptom;
use crate::feedback::FeedbackFunction;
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
}

/// Nodes on the main stem before the first fork
const MAIN_NODES: usize = 9;
/// Leaves drawn at most; larger canopies get larger leaves instead
const MAX_LEAVES: usize = 72;
const MAX_FRUITS: usize = 36;
const GOLDEN_ANGLE: f64 = 2.399_963;

/// Days a leaf needs to expand; its Ca and Fe are settled by then
const EXPANSION_DAYS: usize = 7;

/// Plant on the last of `days`, which must be the crop's history from its first day
pub fn build(c: &Cultivation, days: &[Day], ber_share: f64) -> (PlantGraph, Vec<OrganView>) {
    let day = days.last().expect("at least one simulated day");
    let params = SimulationParams::default_canalization().with_dt(0.02).with_total_time(10.0);
    let mut b = Builder { g: PlantGraph::new(params), views: vec![] };

    let (typical_leaf_m2, fruit_g, fruit_cm, fruit_width) = match c.plant.kind {
        PepperType::Bell => (0.0080, 160.0, 9.0, 7.5),
        PepperType::AnnuumChili => (0.0045, 15.0, 8.0, 2.0),
        PepperType::Chinense => (0.0060, 10.0, 4.0, 3.0),
        PepperType::Baccatum => (0.0055, 12.0, 6.0, 3.0),
        PepperType::Frutescens => (0.0030, 2.0, 3.0, 0.8),
    };
    let leaves = ((day.leaf_area_m2 / typical_leaf_m2).round() as usize).clamp(2, MAX_LEAVES);
    let leaf_cm = (day.leaf_area_m2 / leaves as f64 / 0.6).sqrt() * 100.0;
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
    let shape = |rank: usize| rank as f64 / (leaves - 1) as f64; // 0 = oldest, 1 = youngest
    for rank in 0..leaves {
        let (below, dir, order) = tips.pop_front().expect("every node leaves at least one tip");
        let p = b.g.graph[below].position;
        let len = if order == 0 { stem_internode } else { crown_internode * 0.85f64.powi(order as i32 - 1) };
        // Leaves appear in proportion to leaf area
        let area = day.leaf_area_m2 * (rank + 1) as f64 / leaves as f64;
        let formed = days.iter().position(|d| d.leaf_area_m2 >= area).unwrap_or(days.len() - 1);
        let expanded = &days[(formed + EXPANSION_DAYS).min(days.len() - 1)];
        let node = b.organ("węzeł", TissueType::Internode, [0, 1, 2].map(|k| p[k] + dir[k] * len), 1.0, vec![], 0.0);
        b.g.graph[node].branch_order = order;
        b.link(node, below);

        let azimuth = rank as f64 * GOLDEN_ANGLE;
        let damage = leaf_damage(day, expanded, shape(rank));
        let droop = -0.6 * (1.0 - day.water_factor * day.root_factor) + 0.25;
        let q = b.g.graph[node].position;
        // Young leaves are still expanding
        let size = leaf_cm * (1.15 - 0.6 * shape(rank).powi(4));
        let leaf = b.organ(
            &format!("liść {}", rank + 1),
            TissueType::LeafPrimordium,
            [q[0] + azimuth.cos() * size * 0.6, q[1] + azimuth.sin() * size * 0.6, q[2] + droop * size * 0.6],
            1.0 - damage.first().map_or(0.0, |d| d.strength),
            damage,
            size,
        );
        let l = &mut b.g.graph[leaf];
        l.leaf_area = 1.0;
        l.stage = if shape(rank) > 0.85 { OrganStage::Expanding } else { OrganStage::Mature };
        l.production_rate = if shape(rank) > 0.85 { 0.3 } else { 0.05 };
        b.link(leaf, node);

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
        self.views.push(OrganView { health, symptom: damage.first().map(|d| d.symptom), damage, size_cm, width_cm: 0.0 });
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
const VISIBLE: f64 = 0.15;

/// Symptoms of a leaf by its age rank (0 = oldest, 1 = youngest) and the day it expanded
fn leaf_damage(day: &Day, expanded: &Day, rank: f64) -> Vec<Damage> {
    let lack = |i: usize| 1.0 - day.nutrient_factor[i];
    let old = |x: f64| (1.6 * x - rank).max(0.0);
    let fixed = |i: usize| 1.0 - expanded.nutrient_factor[i];
    let damage = [
        (old(lack(N)), Symptom::OldLeavesYellow),
        (old(lack(P)), Symptom::PurpleLeaves),
        (old(lack(K)), Symptom::OldLeafEdgesBurnt),
        (old(lack(MG)), Symptom::OldLeavesInterveinal),
        (fixed(CA), Symptom::YoungLeavesDeformed),
        (fixed(FE), Symptom::YoungLeavesInterveinal),
        (old(1.0 - day.salt_factor), Symptom::LeafTipBurnSaltCrust),
        (0.8 * (1.0 - day.water_factor), Symptom::Wilting),
        (0.8 * (1.0 - day.root_factor), Symptom::WiltingWetSoil),
    ];
    let mut visible: Vec<Damage> = damage
        .into_iter()
        .filter(|&(strength, _)| strength >= VISIBLE)
        .map(|(strength, symptom)| Damage { symptom, strength: strength.min(1.0) })
        .collect();
    visible.sort_by(|a, b| b.strength.total_cmp(&a.strength));
    visible
}
