use crate::feedback::FeedbackFunction;
use crate::graph::{NutrientState, PlantGraph, TissueNode, TissueType, TransportEdge};
use crate::gravitropism::compute_gravitropic_factors;
use crate::nutrients::{
    advance_calcium_transport, advance_nutrient_transport, ConsumptionRates,
    SoilConcentration, UptakeParams,
};
use crate::phenology::{advance_phenology, can_initiate_fruit, initiate_fruit, PhenologyThresholds};
use crate::simulation::{rk4_step, step_count, write_state_to_graph, SimulationResult, StateVector};
use crate::stress::{update_stress_factors, StressThresholds};
use petgraph::graph::NodeIndex;
use petgraph::visit::EdgeRef;

/// =============================================================================
/// GROWTH CONFIGURATION
/// =============================================================================

#[derive(Debug, Clone, Copy)]
pub struct GrowthConfig {
    pub growth_interval: f64,
    pub extension_length: f64,
    pub new_node_auxin_fraction: f64,
    pub new_edge_strength: f64,
    pub branch_interval: Option<usize>,
    pub branch_angle: f64,
    /// Graviceptive sensitivity (β in Moulia notation): drives bending toward set-point
    pub graviceptive: f64,
    /// Proprioceptive sensitivity (γ in Moulia notation): resists curvature, prevents overshoot.
    /// Must be > 1.0 for stability (ACĖ model hard floor).
    pub proprioceptive: f64,
    /// Elongation zone length (mm) for computing dimensionless B = β·Lgz/γ
    pub elongation_zone_length_mm: f64,
    pub gravity_vector: [f64; 3],
    /// Bias of PIN polarization along gravity (0 = none), see `compute_gravitropic_factors`
    pub gravitropic_pin: f64,
    pub soil: SoilConcentration,
    pub fruit_interval: Option<usize>,
    /// Form a leaf at every new shoot node (a phytomer is internode + node + leaf)
    pub leaves: bool,
}

impl GrowthConfig {
    /// Dimensionless B number: ratio of graviceptive to proprioceptive effects.
    /// Literature values: 2–5 for most species, range 0–10.
    pub fn b_number(&self) -> f64 {
        self.graviceptive * self.elongation_zone_length_mm / self.proprioceptive
    }

    /// Approximate convergence time (model time units): Tc ≈ 1/γ
    pub fn convergence_time(&self) -> f64 {
        1.0 / self.proprioceptive
    }

    /// Check stability condition: proprioceptive > 1 (ACĖ hard floor).
    pub fn is_stable(&self) -> bool {
        self.proprioceptive > 1.0
    }
}

impl Default for GrowthConfig {
    fn default() -> Self {
        Self {
            growth_interval: 1.0,
            extension_length: 1.0,
            new_node_auxin_fraction: 0.1,
            new_edge_strength: 0.1,
            branch_interval: None,
            branch_angle: 0.79,
            graviceptive: 3.0,
            proprioceptive: 3.0,
            elongation_zone_length_mm: 3.0,
            gravity_vector: crate::gravitropism::DEFAULT_GRAVITY,
            gravitropic_pin: 0.0,
            soil: SoilConcentration::default(),
            fruit_interval: None,
            leaves: true,
        }
    }
}

/// =============================================================================
/// APICAL ELONGATION
/// =============================================================================

/// The axis segment (stem or root) that carries a meristem.
fn axis_below(graph: &PlantGraph, meristem: NodeIndex) -> Option<NodeIndex> {
    graph
        .active_neighbors(meristem)
        .into_iter()
        .find(|&i| matches!(graph.graph[i].tissue_type, TissueType::Internode | TissueType::Root))
}

/// Connect `upper` to `lower` with a strong transporter in the direction of auxin
/// flow and a weak one against it.
fn connect(graph: &mut PlantGraph, upper: NodeIndex, lower: NodeIndex, strength: f64) {
    let (p, q) = (graph.graph[upper].position, graph.graph[lower].position);
    let length = norm(sub(p, q)).max(0.1);
    graph.add_edge(upper, lower, TransportEdge::new(length).with_transporter(strength));
    graph.add_edge(lower, upper, TransportEdge::new(length).with_transporter(strength.min(0.01)));
}

/// Move `fraction` of one organ's nutrients into a new organ, conserving mass.
fn split_nutrients(graph: &mut PlantGraph, from: NodeIndex, fraction: f64) -> NutrientState {
    let n = &mut graph.graph[from].nutrients;
    let part = |x: &mut f64| {
        let moved = *x * fraction;
        *x -= moved;
        moved
    };
    NutrientState {
        nitrogen: part(&mut n.nitrogen),
        phosphorus: part(&mut n.phosphorus),
        potassium: part(&mut n.potassium),
        calcium: part(&mut n.calcium),
        iron: part(&mut n.iron),
        manganese: part(&mut n.manganese),
    }
}

/// Insert a new axis segment behind a meristem and move the meristem forward.
/// The replaced parent-meristem edges are deactivated. Undernourished meristems
/// extend less.
fn elongate(
    graph: &mut PlantGraph,
    meristem: NodeIndex,
    config: &GrowthConfig,
    segment_type: TissueType,
    label: &str,
    // (current direction, curvature) -> new curvature
    bend: impl Fn(&[f64; 3], f64) -> f64,
    // positive curvature turns the tip towards this direction
    reference: [f64; 3],
) -> Option<NodeIndex> {
    let parent = axis_below(graph, meristem)?;
    let tip = graph.graph[meristem].clone();
    let dir = unit(sub(tip.position, graph.graph[parent].position));

    let curvature = bend(&dir, tip.curvature);
    let vigour = tip.nutrient_stress_factor.clamp(0.1, 1.0);
    let length = config.extension_length * vigour;
    let new_dir = crate::gravitropism::apply_curvature(&dir, curvature, length, &reference);

    let replaced: Vec<_> = graph
        .graph
        .edges_connecting(parent, meristem)
        .chain(graph.graph.edges_connecting(meristem, parent))
        .map(|e| e.id())
        .collect();
    for e in replaced {
        graph.graph[e].deactivate();
    }

    let nutrients = split_nutrients(graph, meristem, 0.5);
    // The segment left behind is mature: it keeps the curvature it was formed with.
    // The meristem itself always stays inside the elongation zone.
    let mut segment = TissueNode::new(&format!("{label}_{}", graph.node_count()), segment_type, tip.position)
        .with_auxin(tip.auxin * config.new_node_auxin_fraction)
        .with_nutrients(nutrients)
        .with_branch_order(tip.branch_order)
        .with_gravitropic_set_point(tip.gravitropic_set_point)
        .with_elongation_zone(0.0);
    segment.curvature = curvature;
    segment.nutrient_stress_factor = tip.nutrient_stress_factor;
    let segment = graph.add_node(segment);

    let node = &mut graph.graph[meristem];
    node.curvature = curvature;
    for k in 0..3 {
        node.position[k] += new_dir[k] * length;
    }

    connect(graph, segment, parent, config.new_edge_strength);
    connect(graph, meristem, segment, config.new_edge_strength);
    Some(segment)
}

/// Shoot tip elongation: curvature follows dκ/dt = β·sin(θ − θ_GSA) − γ·κ.
/// Returns the new internode, or `None` if the meristem is not attached to an axis.
pub fn apply_apical_elongation(
    graph: &mut PlantGraph,
    meristem_idx: NodeIndex,
    config: &GrowthConfig,
) -> Option<NodeIndex> {
    let set_point = graph.graph[meristem_idx].gravitropic_set_point;
    elongate(
        graph,
        meristem_idx,
        config,
        TissueType::Internode,
        "seg",
        |dir, k| {
            crate::gravitropism::update_curvature(
                k, dir, set_point, config.graviceptive, config.proprioceptive, config.growth_interval, true,
            )
        },
        // θ is measured from the vertical, so κ > 0 (θ > θ_GSA) must turn the tip up
        // and κ < 0 must turn it outwards.
        [0.0, 0.0, 1.0],
    )
}

/// Root tip elongation, apical-sensing AC model: only the tip angle is sensed and
/// positive curvature turns the root towards gravity.
pub fn apply_root_elongation(
    graph: &mut PlantGraph,
    meristem_idx: NodeIndex,
    config: &GrowthConfig,
) -> Option<NodeIndex> {
    elongate(
        graph,
        meristem_idx,
        config,
        TissueType::Root,
        "root_seg",
        |dir, k| {
            crate::gravitropism::update_root_curvature(
                k,
                crate::gravitropism::angle_from_vertical(dir),
                config.graviceptive,
                config.proprioceptive,
                config.growth_interval,
                true,
            )
        },
        [0.0, 0.0, -1.0],
    )
}

/// Attach a leaf primordium to a shoot node, pointing in direction `dir`.
fn add_leaf(graph: &mut PlantGraph, node: NodeIndex, dir: [f64; 3], length: f64) {
    let p = graph.graph[node].position;
    let nutrients = split_nutrients(graph, node, 0.5);
    let order = graph.graph[node].branch_order;
    let mut leaf = TissueNode::new(
        &format!("leaf_{}", graph.node_count()),
        TissueType::LeafPrimordium,
        [p[0] + dir[0] * length, p[1] + dir[1] * length, p[2] + dir[2] * length],
    )
    .with_auxin(0.2)
    .with_production(0.3) // young leaves export auxin into the stem
    .with_degradation(0.3)
    .with_branch_order(order)
    .with_nutrients(nutrients);
    leaf.nutrient_stress_factor = graph.graph[node].nutrient_stress_factor;
    let leaf = graph.add_node(leaf);
    connect(graph, leaf, node, 0.1);
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn norm(v: [f64; 3]) -> f64 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

fn unit(v: [f64; 3]) -> [f64; 3] {
    let n = norm(v).max(1e-9);
    [v[0] / n, v[1] / n, v[2] / n]
}

/// Divergence angle between successive leaves (spiral phyllotaxis)
const GOLDEN_ANGLE: f64 = 2.399_963;

/// Direction at `angle` from `axis`, turned by `azimuth` around it.
fn lateral_direction(axis: [f64; 3], angle: f64, azimuth: f64) -> [f64; 3] {
    let cross = |a: [f64; 3], b: [f64; 3]| {
        [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
    };
    let helper = if axis[2].abs() < 0.9 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] };
    let u = unit(cross(axis, helper));
    let v = cross(axis, u);
    let (sa, ca) = angle.sin_cos();
    let (sz, cz) = azimuth.sin_cos();
    unit([0, 1, 2].map(|k| ca * axis[k] + sa * (cz * u[k] + sz * v[k])))
}

/// =============================================================================
/// LATERAL BRANCHING
/// =============================================================================

/// Fork the main axis: two lateral meristems at ±`branch_angle` from the newest
/// internode of the main shoot. Successive forks are turned by the golden angle.
pub fn apply_lateral_branching(graph: &mut PlantGraph, config: &GrowthConfig) {
    // Main shoot apex: branch order 0 and carried by a stem, not by a root
    let Some((apex, internode)) = graph.graph.node_indices().find_map(|i| {
        let n = &graph.graph[i];
        if n.tissue_type != TissueType::Meristem || n.branch_order != 0 {
            return None;
        }
        let below = axis_below(graph, i)?;
        (graph.graph[below].tissue_type == TissueType::Internode).then_some((i, below))
    }) else {
        return;
    };

    let origin = graph.graph[internode].position;
    let axis = unit(sub(graph.graph[apex].position, origin));
    let length = config.extension_length * 0.7;
    let azimuth = internode.index() as f64 * GOLDEN_ANGLE;
    let order = graph.graph[internode].branch_order + 1;

    for (side, turn) in [("L", 0.0), ("R", std::f64::consts::PI)] {
        let dir = lateral_direction(axis, config.branch_angle, azimuth + turn);
        let nutrients = split_nutrients(graph, internode, 0.25);
        let mut bud = TissueNode::new(
            &format!("lat_{}_{}", side, graph.node_count()),
            TissueType::Meristem,
            [0, 1, 2].map(|k| origin[k] + dir[k] * length),
        )
        .with_production(1.5)
        .with_auxin(0.5)
        .with_branch_order(order)
        .with_gravitropic_set_point(crate::gravitropism::default_gsa(order))
        .with_nutrients(nutrients);
        bud.nutrient_stress_factor = graph.graph[internode].nutrient_stress_factor;
        let bud = graph.add_node(bud);
        connect(graph, bud, internode, config.new_edge_strength);
        // Every lateral arises in the axil of a leaf, which belongs to the main axis
        if !config.leaves {
            add_leaf(graph, internode, dir, length * 0.6);
        }
    }
}

/// =============================================================================
/// DYNAMIC SIMULATION RUNNER (with growth + branching)
/// =============================================================================

/// Run RK4 simulation with periodic apical growth and optional lateral branching.
pub fn run_simulation_with_growth(
    graph: &mut PlantGraph,
    feedback: FeedbackFunction,
    growth_config: &GrowthConfig,
) -> SimulationResult {
    let params = graph.params;
    let n_steps = step_count(params.total_time, params.dt);
    let growth_every = (growth_config.growth_interval / params.dt).round().max(1.0) as usize;
    let export_every = params.export_interval.max(1);

    let uptake = UptakeParams::default();
    let consumption = ConsumptionRates::default();
    let pheno = PhenologyThresholds::default();
    let stress_thresholds = StressThresholds::default();
    let pin_factors = |graph: &PlantGraph| {
        (growth_config.gravitropic_pin > 0.0).then(|| {
            compute_gravitropic_factors(graph, &growth_config.gravity_vector, growth_config.gravitropic_pin)
        })
    };

    let mut state = StateVector::from_graph(graph);
    let mut factors = pin_factors(graph);
    let mut result = SimulationResult::new();
    result.record(0.0, &state);
    let mut events = 0usize;

    for step in 1..=n_steps {
        state.data = rk4_step(graph, &state, feedback, params.dt, factors.as_deref());

        if step % growth_every == 0 {
            write_state_to_graph(graph, &state);
            events += 1;
            growth_event(graph, growth_config, events, &pheno);

            let sub_dt = growth_config.growth_interval / 5.0;
            for _ in 0..5 {
                advance_nutrient_transport(graph, sub_dt, &growth_config.soil, &uptake, &consumption);
                advance_calcium_transport(
                    graph, sub_dt, growth_config.soil.calcium, uptake.km_ca, uptake.vmax_ca, 1.0,
                );
            }
            update_stress_factors(graph, &stress_thresholds);

            state = StateVector::from_graph(graph);
            factors = pin_factors(graph);
        }

        if step % export_every == 0 || step == n_steps {
            result.record(step as f64 * params.dt, &state);
        }
    }

    write_state_to_graph(graph, &state);
    result
}

/// One growth event: ageing, elongation of all tips, branching, fruit set.
fn growth_event(graph: &mut PlantGraph, config: &GrowthConfig, event: usize, pheno: &PhenologyThresholds) {
    advance_phenology(graph, config.growth_interval, pheno);

    let meristems: Vec<_> = graph
        .graph
        .node_indices()
        .filter(|&i| graph.graph[i].tissue_type == TissueType::Meristem)
        .collect();
    for m in meristems {
        let Some(below) = axis_below(graph, m) else { continue };
        if graph.graph[below].tissue_type == TissueType::Root {
            apply_root_elongation(graph, m, config);
        } else if let Some(node) = apply_apical_elongation(graph, m, config) {
            if config.leaves {
                let axis = unit(sub(graph.graph[m].position, graph.graph[node].position));
                let azimuth = event as f64 * GOLDEN_ANGLE;
                add_leaf(graph, node, lateral_direction(axis, 1.1, azimuth), config.extension_length * 0.6);
            }
        }
    }

    if config.branch_interval.is_some_and(|b| b > 0 && event % b == 0) {
        apply_lateral_branching(graph, config);
    }

    if config.fruit_interval.is_some_and(|f| f > 0 && event % f == 0) {
        let forks: Vec<_> = graph.graph.node_indices().filter(|&i| can_initiate_fruit(graph, i)).collect();
        for i in forks {
            initiate_fruit(graph, i, graph.graph[i].auxin);
        }
    }
}

// =============================================================================
// UNIT TESTS
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::SimulationParams;

    fn make_growing_apex(params: SimulationParams) -> PlantGraph {
        let mut graph = PlantGraph::new(params);
        let base = graph.add_node(
            TissueNode::new("base", TissueType::Internode, [0.0, 0.0, 0.0])
                .with_degradation(0.02),
        );
        let apex = graph.add_node(
            TissueNode::new("apex", TissueType::Meristem, [0.0, 0.0, 1.0])
                .with_production(2.0)
                .with_auxin(2.0),
        );
        graph.add_edge(apex, base, crate::graph::TransportEdge::new(1.0));
        graph.add_edge(base, apex, crate::graph::TransportEdge::new(1.0).with_transporter(0.01));
        graph
    }

    #[test]
    fn test_apply_apical_elongation() {
        let params = SimulationParams::default_canalization();
        let mut graph = make_growing_apex(params);
        let config = GrowthConfig::default();

        assert_eq!(graph.node_count(), 2);
        assert_eq!(graph.edge_count(), 2);

        let apex = graph.graph.node_indices().find(|&i| graph.graph[i].tissue_type == TissueType::Meristem).unwrap();
        apply_apical_elongation(&mut graph, apex, &config);

        assert_eq!(graph.node_count(), 3);
        assert_eq!(graph.edge_count(), 6);

        // Old edges should be zeroed (check the edge from parent to meristem)
        let old_forward = graph.graph.edge_indices()
            .find(|&e| {
                let (s, t) = graph.graph.edge_endpoints(e).unwrap();
                let p = graph.graph.node_indices().find(|&i| graph.graph[i].label == "base").unwrap();
                s == p && t == apex
            })
            .unwrap();
        assert!(graph.graph[old_forward].transporter_strength < 0.01,
            "Old edge should be near-zero, got {}", graph.graph[old_forward].transporter_strength);

        let apex_pos = graph.graph[apex].position;
        assert!(apex_pos[2] > 1.0, "Apex should have moved upward, got z={}", apex_pos[2]);
    }

    #[test]
    fn test_growth_increases_node_count() {
        let params = SimulationParams::default_canalization()
            .with_total_time(5.0)
            .with_dt(0.01);
        let mut graph = make_growing_apex(params);
        let feedback = crate::feedback::FeedbackFunction::Quadratic { k: 0.3 };
        let config = GrowthConfig {
            growth_interval: 1.0,
            extension_length: 1.0,
            new_node_auxin_fraction: 0.1,
            new_edge_strength: 0.1,
            branch_interval: None,
            branch_angle: 0.79,
            graviceptive: 0.0,
            proprioceptive: 0.0,
            elongation_zone_length_mm: 3.0,
            gravity_vector: crate::gravitropism::DEFAULT_GRAVITY,
            soil: crate::nutrients::SoilConcentration::default(),
            fruit_interval: None,
            gravitropic_pin: 0.0,
            leaves: false,
        };

        let result = run_simulation_with_growth(&mut graph, feedback, &config);

        assert_eq!(graph.node_count(), 7,
            "Expected 7 nodes (2 initial + 5 growth), got {}", graph.node_count());
        assert!(result.times.len() > 1);
    }

    #[test]
    fn test_apply_root_elongation() {
        let params = SimulationParams::default_canalization();
        let mut graph = crate::preset_graphs::growing_root_2_node(params);
        let config = GrowthConfig {
            growth_interval: 1.0,
            extension_length: 0.1,
            graviceptive: crate::gravitropism::root_params::GRAVICEPTIVE,
            proprioceptive: crate::gravitropism::root_params::PROPRIOCEPTIVE,
            ..GrowthConfig::default()
        };

        assert_eq!(graph.node_count(), 2);

        let apex = graph.graph.node_indices()
            .find(|&i| graph.graph[i].tissue_type == TissueType::Meristem)
            .unwrap();

        apply_root_elongation(&mut graph, apex, &config);

        assert_eq!(graph.node_count(), 3, "Should have added one root segment");

        // The new node should be a Root type
        let has_root_seg = graph.graph.node_indices()
            .any(|i| graph.graph[i].tissue_type == TissueType::Root);
        assert!(has_root_seg, "Should have created a Root tissue node");

        // Meristem should have moved (grown)
        let apex_pos = graph.graph[apex].position;
        assert!(apex_pos[2] < -0.5, "Root apex should have grown downward, got z={}", apex_pos[2]);
    }

    #[test]
    fn test_root_grows_downward() {
        // Simulate a root for many steps — it should bend toward gravity (downward)
        let params = SimulationParams::default_canalization()
            .with_total_time(20.0)
            .with_dt(0.01);
        let mut graph = crate::preset_graphs::growing_root_2_node(params);
        let feedback = crate::feedback::FeedbackFunction::Quadratic { k: 0.3 };
        let config = GrowthConfig {
            growth_interval: 1.0,
            extension_length: 0.1,
            graviceptive: crate::gravitropism::root_params::GRAVICEPTIVE,
            proprioceptive: crate::gravitropism::root_params::PROPRIOCEPTIVE,
            new_node_auxin_fraction: 0.1,
            new_edge_strength: 0.1,
            branch_interval: None,
            branch_angle: 0.79,
            elongation_zone_length_mm: crate::gravitropism::root_params::GROWTH_ZONE_MM,
            gravity_vector: crate::gravitropism::DEFAULT_GRAVITY,
            soil: crate::nutrients::SoilConcentration::default(),
            fruit_interval: None,
            gravitropic_pin: 0.0,
            leaves: false,
        };

        let _ = run_simulation_with_growth(&mut graph, feedback, &config);

        // Find the root apex (meristem) — it should be below the starting position
        let apex = graph.graph.node_indices()
            .find(|&i| graph.graph[i].tissue_type == TissueType::Meristem)
            .unwrap();
        let apex_z = graph.graph[apex].position[2];
        assert!(apex_z < -1.0,
            "Root should have grown significantly downward, got z={}", apex_z);
    }

    #[test]
    fn test_branching_creates_lateral_meristems() {
        let params = SimulationParams::default_canalization()
            .with_total_time(10.0)
            .with_dt(0.01);
        let mut graph = make_growing_apex(params);
        let feedback = crate::feedback::FeedbackFunction::Quadratic { k: 0.3 };
        let config = GrowthConfig {
            growth_interval: 1.0,
            extension_length: 1.0,
            new_node_auxin_fraction: 0.1,
            new_edge_strength: 0.1,
            branch_interval: Some(3),  // branch every 3rd growth event
            branch_angle: 0.79,
            graviceptive: 0.0,
            proprioceptive: 0.0,
            elongation_zone_length_mm: 3.0,
            gravity_vector: crate::gravitropism::DEFAULT_GRAVITY,
            soil: crate::nutrients::SoilConcentration::default(),
            fruit_interval: None,
            gravitropic_pin: 0.0,
            leaves: false,
        };

        let _ = run_simulation_with_growth(&mut graph, feedback, &config);

        // 10s / 1s interval = 10 growth events
        // Branching every 3 events: 10/3 = 3 branching events
        // Each branch creates 2 lateral meristems = 6 new meristems
        // Total: 2 initial + 10 stem internodes + 6 lateral meristems = 18 nodes
        // But laterals also grow, adding their own internodes...
        // Let's just check that we have more than non-branching case
        let n_meristems = graph.graph.node_indices()
            .filter(|&i| graph.graph[i].tissue_type == TissueType::Meristem)
            .count();
        assert!(n_meristems > 1,
            "Should have multiple meristems with branching, got {}", n_meristems);
        assert!(graph.node_count() > 12,
            "Should have more nodes with branching, got {}", graph.node_count());
    }
}
