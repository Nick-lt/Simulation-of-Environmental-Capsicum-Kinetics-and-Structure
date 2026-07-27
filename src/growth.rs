use crate::feedback::FeedbackFunction;
use crate::graph::{PlantGraph, TissueNode, TissueType, TransportEdge};
use crate::gravitropism::{compute_gravitropic_factors, gravitropic_growth_direction};
use crate::nutrients::{
    advance_calcium_transport, advance_nutrient_transport, ConsumptionRates,
    SoilConcentration, UptakeParams,
};
use crate::phenology::{advance_phenology, can_initiate_fruit, initiate_fruit, PhenologyThresholds};
use crate::simulation::{rk4_step, SimulationResult, StateVector};
use crate::stress::{update_stress_factors, StressThresholds};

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
    pub gravitropic_sensitivity_pin: f64,
    pub gravitropic_sensitivity_growth: f64,
    pub gravity_vector: [f64; 3],
    pub soil: SoilConcentration,
    pub fruit_interval: Option<usize>,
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
            gravitropic_sensitivity_pin: 0.0,
            gravitropic_sensitivity_growth: 0.0,
            gravity_vector: crate::gravitropism::DEFAULT_GRAVITY,
            soil: SoilConcentration::default(),
            fruit_interval: None,
        }
    }
}

/// =============================================================================
/// STATE-TO-GRAPH SYNC
/// =============================================================================

/// Write current state vector back into graph node/edge weights.
pub fn write_state_to_graph(graph: &mut PlantGraph, state: &StateVector) {
    for (i, node) in graph.graph.node_weights_mut().enumerate() {
        node.auxin = state.node_concentration(i);
    }
    for edge_idx in graph.graph.edge_indices() {
        let state_idx = state.edge_to_idx[edge_idx.index()];
        graph.graph[edge_idx].transporter_strength = state.data[state_idx];
    }
}

/// =============================================================================
/// APICAL ELONGATION
/// =============================================================================

/// Find the nearest node below a meristem by Euclidean distance.
fn find_downward_parent(graph: &PlantGraph, meristem: petgraph::graph::NodeIndex)
    -> petgraph::graph::NodeIndex
{
    let meristem_pos = graph.graph[meristem].position;
    let mut candidates: Vec<_> = graph.graph.edge_indices()
        .filter(|&e| {
            let (_, tgt) = graph.graph.edge_endpoints(e).unwrap();
            tgt == meristem
        })
        .map(|e| {
            let (src, _) = graph.graph.edge_endpoints(e).unwrap();
            src
        })
        .collect();

    if candidates.is_empty() {
        panic!("Meristem {:?} has no incoming edges", meristem);
    }

    candidates.sort_by(|&a, &b| {
        let da = (graph.graph[a].position[0] - meristem_pos[0]).powi(2)
            + (graph.graph[a].position[1] - meristem_pos[1]).powi(2)
            + (graph.graph[a].position[2] - meristem_pos[2]).powi(2);
        let db = (graph.graph[b].position[0] - meristem_pos[0]).powi(2)
            + (graph.graph[b].position[1] - meristem_pos[1]).powi(2)
            + (graph.graph[b].position[2] - meristem_pos[2]).powi(2);
        da.partial_cmp(&db).unwrap()
    });
    candidates[0]
}

/// Apply apical elongation: insert a new internode behind a meristem
/// and move the meristem forward. Old direct edges are zeroed out.
pub fn apply_apical_elongation(
    graph: &mut PlantGraph,
    meristem_idx: petgraph::graph::NodeIndex,
    config: &GrowthConfig,
) {
    let parent = find_downward_parent(graph, meristem_idx);

    let meristem_pos = graph.graph[meristem_idx].position;
    let meristem_auxin = graph.graph[meristem_idx].auxin;
    let parent_pos = graph.graph[parent].position;

    let dx = meristem_pos[0] - parent_pos[0];
    let dy = meristem_pos[1] - parent_pos[1];
    let dz = meristem_pos[2] - parent_pos[2];
    let dir_len = (dx * dx + dy * dy + dz * dz).sqrt().max(0.001);
    let nd = [dx / dir_len, dy / dir_len, dz / dir_len];
    let dist_parent_old = dir_len;

    // Compute gravitropic growth direction correction
    let growth_dir = if config.gravitropic_sensitivity_growth > 0.0 {
        gravitropic_growth_direction(&nd, &config.gravity_vector, config.gravitropic_sensitivity_growth)
    } else {
        nd
    };

    // Zero out old direct edges between parent and meristem
    for edge in graph.graph.edge_indices() {
        let (src, tgt) = graph.graph.edge_endpoints(edge).unwrap();
        if (src == parent && tgt == meristem_idx) || (src == meristem_idx && tgt == parent) {
            graph.graph[edge].transporter_strength = 0.001;
            graph.graph[edge].diffusion_coefficient = 0.0;
        }
    }

    // New internode at the old meristem position
    let new_label = format!("seg_{}", graph.node_count());
    let new_node = graph.add_node(
        TissueNode::new(&new_label, TissueType::Internode, meristem_pos)
            .with_auxin(meristem_auxin * config.new_node_auxin_fraction),
    );

    // Move meristem forward in the (possibly corrected) growth direction
    graph.graph[meristem_idx].position = [
        meristem_pos[0] + growth_dir[0] * config.extension_length,
        meristem_pos[1] + growth_dir[1] * config.extension_length,
        meristem_pos[2] + growth_dir[2] * config.extension_length,
    ];

    // parent <-> new_internode
    graph.add_edge(
        new_node,
        parent,
        TransportEdge::new(dist_parent_old).with_transporter(config.new_edge_strength),
    );
    graph.add_edge(
        parent,
        new_node,
        TransportEdge::new(dist_parent_old).with_transporter(0.01),
    );

    // new_internode <-> meristem
    graph.add_edge(
        meristem_idx,
        new_node,
        TransportEdge::new(config.extension_length).with_transporter(config.new_edge_strength),
    );
    graph.add_edge(
        new_node,
        meristem_idx,
        TransportEdge::new(config.extension_length).with_transporter(0.01),
    );
}

/// =============================================================================
/// LATERAL BRANCHING
/// =============================================================================

/// Find the apex meristem with highest z position (main shoot tip).
fn find_main_apex(graph: &PlantGraph) -> Option<petgraph::graph::NodeIndex> {
    graph.graph.node_indices()
        .filter(|&i| graph.graph[i].tissue_type == TissueType::Meristem)
        .max_by(|&a, &b| {
            graph.graph[a].position[2]
                .partial_cmp(&graph.graph[b].position[2])
                .unwrap()
        })
}

/// Find the internode directly below a meristem (the one connected by forward edge).
fn find_internode_below(graph: &PlantGraph, meristem: petgraph::graph::NodeIndex)
    -> Option<petgraph::graph::NodeIndex>
{
    graph.graph.edge_indices()
        .filter(|&e| {
            let (_src, tgt) = graph.graph.edge_endpoints(e).unwrap();
            tgt == meristem
        })
        .find(|&e| {
            let (src, _) = graph.graph.edge_endpoints(e).unwrap();
            graph.graph[src].tissue_type == TissueType::Internode
        })
        .map(|e| {
            let (src, _) = graph.graph.edge_endpoints(e).unwrap();
            src
        })
}

/// Create a lateral meristem branching off from the newest internode.
/// Two laterals are created symmetrically at +branch_angle and -branch_angle.
pub fn apply_lateral_branching(
    graph: &mut PlantGraph,
    config: &GrowthConfig,
) {
    let apex = match find_main_apex(graph) {
        Some(a) => a,
        None => return,
    };
    let internode = match find_internode_below(graph, apex) {
        Some(i) => i,
        None => return,
    };

    let internode_pos = graph.graph[internode].position;
    let apex_pos = graph.graph[apex].position;

    // Axis direction (from internode toward apex)
    let dx = apex_pos[0] - internode_pos[0];
    let dy = apex_pos[1] - internode_pos[1];
    let dz = apex_pos[2] - internode_pos[2];
    let dir_len = (dx * dx + dy * dy + dz * dz).sqrt().max(0.001);
    let axis = [dx / dir_len, dy / dir_len, dz / dir_len];
    let branch_len = config.extension_length * 0.7;

    // Build orthonormal basis: perp1, perp2 perpendicular to axis
    let helper = if axis[2].abs() < 0.9 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] };
    let perp1 = [
        axis[1] * helper[2] - axis[2] * helper[1],
        axis[2] * helper[0] - axis[0] * helper[2],
        axis[0] * helper[1] - axis[1] * helper[0],
    ];
    let p1_len = (perp1[0] * perp1[0] + perp1[1] * perp1[1] + perp1[2] * perp1[2]).sqrt().max(0.001);
    let perp1 = [perp1[0] / p1_len, perp1[1] / p1_len, perp1[2] / p1_len];
    let perp2 = [
        axis[1] * perp1[2] - axis[2] * perp1[1],
        axis[2] * perp1[0] - axis[0] * perp1[2],
        axis[0] * perp1[1] - axis[1] * perp1[0],
    ];

    // Two lateral buds branching symmetrically relative to the main axis
    let (sa, ca) = (config.branch_angle.sin(), config.branch_angle.cos().max(0.3));
    for (side, angle_sign) in [("L", 1.0), ("R", -1.0)] {
        let lateral_dir = [
            ca * axis[0] + angle_sign * sa * perp1[0],
            ca * axis[1] + angle_sign * sa * perp1[1],
            ca * axis[2] + angle_sign * sa * perp1[2],
        ];
        let ld_len = (lateral_dir[0] * lateral_dir[0] + lateral_dir[1] * lateral_dir[1] + lateral_dir[2] * lateral_dir[2]).sqrt().max(0.001);
        let lateral_dir = [lateral_dir[0] / ld_len, lateral_dir[1] / ld_len, lateral_dir[2] / ld_len];

        let lateral_pos = [
            internode_pos[0] + lateral_dir[0] * branch_len,
            internode_pos[1] + lateral_dir[1] * branch_len,
            internode_pos[2] + lateral_dir[2] * branch_len,
        ];

        let lateral = graph.add_node(
            TissueNode::new(
                &format!("lat_{}_{}", side, graph.node_count()),
                TissueType::Meristem,
                lateral_pos,
            )
            .with_production(1.5)
            .with_auxin(0.5),
        );

        let dist = ((lateral_pos[0] - internode_pos[0]).powi(2)
            + (lateral_pos[1] - internode_pos[1]).powi(2)
            + (lateral_pos[2] - internode_pos[2]).powi(2))
            .sqrt()
            .max(0.1);

        graph.add_edge(
            internode,
            lateral,
            TransportEdge::new(dist).with_transporter(config.new_edge_strength * 0.5),
        );
        graph.add_edge(
            lateral,
            internode,
            TransportEdge::new(dist).with_transporter(0.01),
        );

        // Add a leaf primordium at the branching point
        let leaf_label = format!("lf_{}_{}", side, graph.node_count());
        let leaf_pos = [
            internode_pos[0] + lateral_dir[0] * branch_len * 0.4 + perp2[0] * 0.15,
            internode_pos[1] + lateral_dir[1] * branch_len * 0.4 + perp2[1] * 0.15,
            internode_pos[2] + lateral_dir[2] * branch_len * 0.4 + perp2[2] * 0.15,
        ];
        let leaf = graph.add_node(
            TissueNode::new(&leaf_label, TissueType::LeafPrimordium, leaf_pos)
                .with_auxin(0.2)
                .with_degradation(0.3),
        );
        let leaf_dist = 0.3_f64.max(
            ((leaf_pos[0] - lateral_pos[0]).powi(2)
                + (leaf_pos[1] - lateral_pos[1]).powi(2)
                + (leaf_pos[2] - lateral_pos[2]).powi(2))
                .sqrt(),
        );
        graph.add_edge(
            lateral,
            leaf,
            TransportEdge::new(leaf_dist).with_transporter(0.1),
        );
        graph.add_edge(
            leaf,
            lateral,
            TransportEdge::new(leaf_dist).with_transporter(0.01),
        );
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
    let n_steps = (params.total_time / params.dt).ceil() as usize;
    let growth_step_interval = (growth_config.growth_interval / params.dt).round() as usize;

    let mut state = StateVector::from_graph(graph);
    let mut times = Vec::new();
    let mut states = Vec::new();
    let mut step_n_nodes = Vec::new();
    let mut step_n_edges = Vec::new();

    times.push(0.0);
    states.push(state.data.clone());
    step_n_nodes.push(state.n_nodes);
    step_n_edges.push(state.n_edges);

    let mut growth_event_count = 0usize;
    let uptake = UptakeParams::default();
    let consumption = ConsumptionRates::default();
    let pheno = PhenologyThresholds::default();
    let stress_thresholds = StressThresholds::default();

    for step in 0..n_steps {
        // Precompute gravitropic factors for PIN polarization
        let grav_factors = if growth_config.gravitropic_sensitivity_pin > 0.0 {
            Some(compute_gravitropic_factors(
                graph,
                &growth_config.gravity_vector,
                growth_config.gravitropic_sensitivity_pin,
            ))
        } else {
            None
        };

        let new_data = rk4_step(graph, &state, feedback, params.dt, grav_factors.as_deref());
        state.data = new_data;

        if growth_step_interval > 0 && (step + 1) % growth_step_interval == 0 {
            write_state_to_graph(graph, &state);
            growth_event_count += 1;

            advance_phenology(graph, growth_config.growth_interval, &pheno);

            // Grow all existing meristems (main apex + laterals)
            let meristems: Vec<_> = graph.graph.node_indices()
                .filter(|&i| graph.graph[i].tissue_type == TissueType::Meristem)
                .collect();
            for &m in &meristems {
                if graph.graph.node_weight(m).is_some() {
                    apply_apical_elongation(graph, m, growth_config);
                }
            }

            // Create lateral branches at configured interval
            if let Some(bi) = growth_config.branch_interval {
                if bi > 0 && growth_event_count.is_multiple_of(bi) {
                    apply_lateral_branching(graph, growth_config);
                }
            }

            // Fruit initiation at mature internodes near lateral meristems
            if let Some(fi) = growth_config.fruit_interval {
                if fi > 0 && growth_event_count.is_multiple_of(fi) {
                    let candidates: Vec<_> = graph.graph.node_indices()
                        .filter(|&i| can_initiate_fruit(graph, i))
                        .collect();
                    for &c in &candidates {
                        initiate_fruit(graph, c, graph.graph[c].auxin);
                    }
                }
            }

            // Nutrient transport (N/P/K + Ca) and stress update
            let n_substeps = 5usize;
            let sub_dt = growth_config.growth_interval / n_substeps as f64;
            for _ in 0..n_substeps {
                advance_nutrient_transport(graph, sub_dt, &growth_config.soil, &uptake, &consumption);
                advance_calcium_transport(
                    graph, sub_dt,
                    growth_config.soil.calcium,
                    uptake.km_ca, uptake.vmax_ca,
                    1.0,
                );
            }
            update_stress_factors(graph, &stress_thresholds);

            state = StateVector::from_graph(graph);
        }

        if (step + 1) % params.export_interval == 0 {
            times.push((step + 1) as f64 * params.dt);
            states.push(state.data.clone());
            step_n_nodes.push(state.n_nodes);
            step_n_edges.push(state.n_edges);
        }
    }

    SimulationResult {
        times,
        states,
        step_n_nodes,
        step_n_edges,
        edge_to_idx: state.edge_to_idx,
        idx_to_edge: state.idx_to_edge,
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
            gravitropic_sensitivity_pin: 0.0,
            gravitropic_sensitivity_growth: 0.0,
            gravity_vector: crate::gravitropism::DEFAULT_GRAVITY,
            soil: crate::nutrients::SoilConcentration::default(),
            fruit_interval: None,
        };

        let result = run_simulation_with_growth(&mut graph, feedback, &config);

        assert_eq!(graph.node_count(), 7,
            "Expected 7 nodes (2 initial + 5 growth), got {}", graph.node_count());
        assert!(result.times.len() > 1);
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
            gravitropic_sensitivity_pin: 0.0,
            gravitropic_sensitivity_growth: 0.0,
            gravity_vector: crate::gravitropism::DEFAULT_GRAVITY,
            soil: crate::nutrients::SoilConcentration::default(),
            fruit_interval: None,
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
