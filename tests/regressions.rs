//! Regression tests for defects found in the 2026-12 audit.
use capsicum_fspm::feedback::FeedbackFunction;
use capsicum_fspm::gravitropism::angle_from_vertical;
use capsicum_fspm::graph::{NutrientState, PlantGraph, SimulationParams, TissueNode, TissueType, TransportEdge};
use capsicum_fspm::growth::{apply_apical_elongation, run_simulation_with_growth, GrowthConfig};
use capsicum_fspm::nutrients::{advance_calcium_transport, SoilConcentration};
use capsicum_fspm::phenology::initiate_fruit;
use capsicum_fspm::simulation::run_simulation;

fn params(total: f64) -> SimulationParams {
    SimulationParams::default_canalization().with_total_time(total)
}

fn ca(c: f64) -> NutrientState {
    NutrientState { calcium: c, ..NutrientState::zeros() }
}

fn link(g: &mut PlantGraph, a: petgraph::graph::NodeIndex, b: petgraph::graph::NodeIndex) {
    g.add_edge(a, b, TransportEdge::new(1.0));
    g.add_edge(b, a, TransportEdge::new(1.0));
}

/// Fruits hang below their node; xylem routing must not depend on height.
#[test]
fn hanging_fruit_receives_calcium() {
    let mut g = PlantGraph::new(params(1.0));
    let root = g.add_node(TissueNode::new("root", TissueType::Root, [0.0, 0.0, -3.0]).with_nutrients(ca(3.0)));
    let stem = g.add_node(TissueNode::new("stem", TissueType::Internode, [0.0, 0.0, 0.0]));
    link(&mut g, root, stem);
    let fruit = initiate_fruit(&mut g, stem, 1.0).unwrap();
    for _ in 0..200 {
        advance_calcium_transport(&mut g, 0.1, 5.0, 2.0, 0.06, 1.0);
    }
    assert!(g.graph[fruit].nutrients.calcium > 0.01, "fruit Ca = {}", g.graph[fruit].nutrients.calcium);
}

/// Without uptake, transport may only move calcium around, whatever the step size.
#[test]
fn calcium_transport_conserves_mass_for_large_steps() {
    let mut g = PlantGraph::new(params(1.0));
    let root = g.add_node(TissueNode::new("root", TissueType::Root, [0.0, 0.0, -1.0]).with_nutrients(ca(2.0)));
    let stem = g.add_node(TissueNode::new("stem", TissueType::Internode, [0.0, 0.0, 0.0]));
    let leaf = g.add_node(TissueNode::new("leaf", TissueType::LeafPrimordium, [0.0, 0.0, 1.0]).with_leaf_area(1.0));
    link(&mut g, root, stem);
    link(&mut g, stem, leaf);
    advance_calcium_transport(&mut g, 4.0, 0.0, 2.0, 0.06, 1.0);
    let total: f64 = g.graph.node_weights().map(|n| n.nutrients.calcium).sum();
    assert!((total - 2.0).abs() < 1e-9, "total Ca = {total}, expected 2.0");
}

/// A branch that starts steeper than its set-point angle must lean out towards it.
#[test]
fn branch_steeper_than_set_point_converges_to_it() {
    let mut g = PlantGraph::new(params(1.0));
    let gsa = 50f64.to_radians();
    let start = 20f64.to_radians();
    let base = g.add_node(TissueNode::new("base", TissueType::Internode, [0.0, 0.0, 0.0]));
    let tip = g.add_node(
        TissueNode::new("tip", TissueType::Meristem, [start.sin(), 0.0, start.cos()]).with_gravitropic_set_point(gsa),
    );
    link(&mut g, base, tip);
    let cfg = GrowthConfig::default();
    let mut angle = start;
    for _ in 0..60 {
        let before = g.graph[tip].position;
        apply_apical_elongation(&mut g, tip, &cfg);
        let after = g.graph[tip].position;
        angle = angle_from_vertical(&[after[0] - before[0], after[1] - before[1], after[2] - before[2]]);
    }
    assert!((angle - gsa).abs() < 0.1, "final angle {:.1} deg, expected 50", angle.to_degrees());
}

/// Edges replaced by a new internode are gone; feedback must not revive them.
#[test]
fn replaced_edges_stay_dead() {
    let mut g = PlantGraph::new(params(5.0));
    let base = g.add_node(TissueNode::new("base", TissueType::Internode, [0.0, 0.0, 0.0]));
    let tip = g.add_node(TissueNode::new("tip", TissueType::Meristem, [0.0, 0.0, 1.0]).with_production(2.0).with_auxin(2.0));
    link(&mut g, tip, base);
    let old = g.graph.find_edge(tip, base).unwrap();
    run_simulation_with_growth(&mut g, FeedbackFunction::Quadratic { k: 0.3 }, &GrowthConfig::default());
    let t = g.graph[old].transporter_strength;
    assert!(t < 0.002, "replaced edge regained strength {t}");
}

#[test]
fn at_most_one_fruit_per_node() {
    let mut g = capsicum_fspm::preset_graphs::growing_apex_2_node(params(20.0));
    let cfg = GrowthConfig { branch_interval: Some(3), fruit_interval: Some(2), ..GrowthConfig::default() };
    run_simulation_with_growth(&mut g, FeedbackFunction::Quadratic { k: 0.3 }, &cfg);
    let mut fruits = 0;
    for i in g.graph.node_indices() {
        let mut f: Vec<_> = g.graph.neighbors(i).filter(|&j| g.graph[j].tissue_type == TissueType::Fruit).collect();
        f.sort();
        f.dedup();
        fruits += f.len();
        assert!(f.len() <= 1, "{} carries {} fruits", g.graph[i].label, f.len());
    }
    assert!(fruits > 0, "no fruit was set at all");
}

/// The last exported state must be the state at total_time.
#[test]
fn final_state_is_always_exported() {
    let mut p = params(1.0);
    p.export_interval = 33;
    let r = run_simulation(&capsicum_fspm::preset_graphs::linear_3_node(p), FeedbackFunction::default());
    assert!((r.times.last().unwrap() - 1.0).abs() < 1e-9, "last time {}", r.times.last().unwrap());
}

/// Uniform transporters are the opposite of canalization.
#[test]
fn uniform_transporters_are_not_canalized() {
    let mut p = params(0.01).with_alpha(0.0).with_beta(0.0);
    p.export_interval = 1;
    let g = capsicum_fspm::preset_graphs::generate_grid_tissue(3, 3, p);
    let r = run_simulation(&g, FeedbackFunction::default());
    assert!(r.check_canalization(r.times.len() - 1, 0.8).is_empty());
}

#[test]
fn sigmoid_feedback_is_zero_without_flux() {
    assert_eq!(FeedbackFunction::Sigmoid { k: 0.3, w: 0.3 }.eval(0.0), 0.0);
}

/// Soil fertility used to have no effect at all: the growing plant had no root.
#[test]
fn soil_fertility_drives_growth() {
    let grow = |level: f64| {
        let mut g = capsicum_fspm::preset_graphs::seedling_4_node(params(20.0));
        let soil = SoilConcentration { nitrogen: level, phosphorus: level, potassium: level, calcium: level };
        run_simulation_with_growth(&mut g, FeedbackFunction::default(), &GrowthConfig { soil, ..GrowthConfig::default() });
        let height = g.graph.node_weights().map(|n| n.position[2]).fold(0.0, f64::max);
        let stress = g.graph.node_weights().map(|n| n.nutrient_stress_factor).sum::<f64>() / g.node_count() as f64;
        (height, stress)
    };
    let (poor, fertile) = (grow(0.1), grow(5.0));
    assert!(fertile.0 > 2.0 * poor.0, "height: poor {} fertile {}", poor.0, fertile.0);
    assert!(fertile.1 > 0.9 && poor.1 < 0.3, "status: poor {} fertile {}", poor.1, fertile.1);
}

#[test]
fn low_calcium_stresses_fruits_not_leaves() {
    let run = |soil_ca: f64| {
        let mut g = capsicum_fspm::preset_graphs::seedling_4_node(params(40.0));
        let soil = SoilConcentration { calcium: soil_ca, ..SoilConcentration::default() };
        let cfg = GrowthConfig { soil, branch_interval: Some(5), fruit_interval: Some(5), ..GrowthConfig::default() };
        run_simulation_with_growth(&mut g, FeedbackFunction::default(), &cfg);
        let mean = |t: TissueType| {
            let v: Vec<f64> = g.graph.node_weights().filter(|n| n.tissue_type == t && n.age > 5.0).map(|n| n.nutrient_stress_factor).collect();
            v.iter().sum::<f64>() / v.len() as f64
        };
        (mean(TissueType::Fruit), mean(TissueType::LeafPrimordium))
    };
    let (low, good) = (run(0.1), run(4.0));
    assert!(low.0 < 0.3 && low.1 > 0.8, "low Ca: fruit {} leaf {}", low.0, low.1);
    assert!(good.0 > 0.8, "good Ca: fruit {}", good.0);
}

/// Bad parameters are reported, they do not crash the server.
#[test]
fn invalid_feedback_is_rejected() {
    use capsicum_fspm::validation::validate_feedback;
    assert!(validate_feedback(&FeedbackFunction::Hill { k: 0.3, n: -1.0 }).is_err());
    assert!(validate_feedback(&FeedbackFunction::Sigmoid { k: 0.3, w: 0.0 }).is_err());
    assert!(validate_feedback(&FeedbackFunction::default()).is_ok());
}
