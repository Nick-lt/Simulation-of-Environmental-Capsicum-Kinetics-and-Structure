use crate::graph::{PlantGraph, SimulationParams, TissueNode, TissueType, TransportEdge};
use petgraph::graph::NodeIndex;
use rand::{rngs::StdRng, Rng, SeedableRng};

/// =============================================================================
/// MANUAL TEST GRAPHS (for unit tests and validation)
/// =============================================================================

/// Simple 3-node linear chain: source → mid → sink
/// Used for verifying flux equations by hand.
pub fn linear_3_node(params: SimulationParams) -> PlantGraph {
    let mut graph = PlantGraph::new(params);

    let n0 = graph.add_node(
        TissueNode::new("source", TissueType::Meristem, [0.0, 0.0, 1.0])
            .with_production(1.0)
            .with_auxin(1.0),
    );
    let n1 = graph.add_node(
        TissueNode::new("mid", TissueType::Internode, [0.0, 0.0, 0.0]).with_auxin(0.0),
    );
    let n2 = graph.add_node(
        TissueNode::new("sink", TissueType::Root, [0.0, 0.0, -1.0])
            .with_degradation(0.5),
    );

    graph.add_edge(n0, n1, TransportEdge::new(1.0).with_transporter(0.1));
    graph.add_edge(n1, n2, TransportEdge::new(1.0).with_transporter(0.1));

    // Add reverse edges for bidirectional diffusion
    graph.add_edge(n1, n0, TransportEdge::new(1.0).with_transporter(0.01));
    graph.add_edge(n2, n1, TransportEdge::new(1.0).with_transporter(0.01));

    graph
}

/// Y-shaped graph: one source, two competing sinks
/// Tests whether canalization selects one dominant path.
pub fn y_shaped_5_node(params: SimulationParams) -> PlantGraph {
    let mut graph = PlantGraph::new(params);

    let source = graph.add_node(
        TissueNode::new("apex", TissueType::Meristem, [0.0, 0.0, 2.0])
            .with_production(2.0)
            .with_auxin(2.0),
    );
    let mid = graph.add_node(
        TissueNode::new("stem", TissueType::Internode, [0.0, 0.0, 1.0]).with_auxin(0.0),
    );
    let left_sink = graph.add_node(
        TissueNode::new("left_leaf", TissueType::LeafPrimordium, [-1.0, 0.0, 0.0])
            .with_degradation(0.3),
    );
    let right_sink = graph.add_node(
        TissueNode::new("right_leaf", TissueType::LeafPrimordium, [1.0, 0.0, 0.0])
            .with_degradation(0.3),
    );
    let bottom = graph.add_node(
        TissueNode::new("base", TissueType::Internode, [0.0, 0.0, 0.0]).with_degradation(0.1),
    );

    // Forward edges (main transport)
    graph.add_edge(source, mid, TransportEdge::new(1.0));
    graph.add_edge(mid, left_sink, TransportEdge::new(1.414));
    graph.add_edge(mid, right_sink, TransportEdge::new(1.414));
    graph.add_edge(mid, bottom, TransportEdge::new(1.0));

    // Weak reverse edges
    graph.add_edge(mid, source, TransportEdge::new(1.0).with_transporter(0.01));
    graph.add_edge(left_sink, mid, TransportEdge::new(1.414).with_transporter(0.01));
    graph.add_edge(right_sink, mid, TransportEdge::new(1.414).with_transporter(0.01));
    graph.add_edge(bottom, mid, TransportEdge::new(1.0).with_transporter(0.01));

    graph
}

/// Apical bud with 4 leaf primordia arranged radially
/// Classic test for phyllotaxis pattern emergence.
/// Creates 7 nodes: apex + stem + 4 primordia + base
pub fn apical_bud_7_node(params: SimulationParams) -> PlantGraph {
    let mut graph = PlantGraph::new(params);

    let apex = graph.add_node(
        TissueNode::new("SAM", TissueType::Meristem, [0.0, 0.0, 1.0])
            .with_production(3.0)
            .with_auxin(3.0),
    );

    let stem = graph.add_node(
        TissueNode::new("stem", TissueType::Internode, [0.0, 0.0, 0.0]).with_auxin(0.0),
    );

    // 4 leaf primordia in horizontal plane
    let angles = [0.0, 90.0, 180.0, 270.0_f64];
    let primordia: Vec<NodeIndex> = angles
        .iter()
        .enumerate()
        .map(|(i, &angle_deg)| {
            let rad = angle_deg.to_radians();
            let x = rad.cos();
            let y = rad.sin();
            graph.add_node(
                TissueNode::new(
                    &format!("leaf_{}", i),
                    TissueType::LeafPrimordium,
                    [x, y, 0.5],
                )
                .with_degradation(0.4),
            )
        })
        .collect();

    // Apex to stem (main transport axis)
    graph.add_edge(apex, stem, TransportEdge::new(1.0));
    graph.add_edge(stem, apex, TransportEdge::new(1.0).with_transporter(0.01));

    // Apex to each primordium
    for &prim in &primordia {
        let dist = 1.414; // sqrt(1^2 + 1^2) approximately
        graph.add_edge(apex, prim, TransportEdge::new(dist));
        graph.add_edge(prim, apex, TransportEdge::new(dist).with_transporter(0.01));
    }

    // Stem down to base
    let base = graph.add_node(
        TissueNode::new("base", TissueType::Internode, [0.0, 0.0, -1.0]).with_degradation(0.2),
    );
    graph.add_edge(stem, base, TransportEdge::new(1.0));
    graph.add_edge(base, stem, TransportEdge::new(1.0).with_transporter(0.01));

    graph
}

/// A growing root: root base + root apical meristem.
/// Uses the apical-sensing AC model (tip angle only, flipped gravity sign).
pub fn growing_root_2_node(params: SimulationParams) -> PlantGraph {
    let mut graph = PlantGraph::new(params);

    // Root base (non-growing anchor)
    let root_base = graph.add_node(
        TissueNode::new("root_base", TissueType::Root, [0.0, 0.0, 0.0])
            .with_degradation(0.2),
    );
    // Root apical meristem at the tip — this is the growing point
    let root_apex = graph.add_node(
        TissueNode::new("root_apex", TissueType::Meristem, [0.0, 0.0, -0.5])
            .with_production(1.5)
            .with_auxin(1.5)
            .with_elongation_zone(30.0),
    );

    // Forward edge (from meristem toward base)
    graph.add_edge(root_apex, root_base, TransportEdge::new(0.5));
    // Weak reverse edge
    graph.add_edge(root_base, root_apex, TransportEdge::new(0.5).with_transporter(0.01));

    graph
}

/// A seedling with a shoot tip and a root tip. The root is what lets soil nutrients
/// into the plant; a graph without one gets none.
pub fn seedling_4_node(params: SimulationParams) -> PlantGraph {
    let mut graph = growing_apex_2_node(params);
    let base = NodeIndex::new(0);
    let collar = graph.add_node(
        TissueNode::new("root_collar", TissueType::Root, [0.0, 0.0, -0.5]).with_degradation(0.2),
    );
    let tip = graph.add_node(
        TissueNode::new("root_tip", TissueType::Meristem, [0.0, 0.0, -1.0])
            .with_production(0.3)
            .with_auxin(0.3),
    );
    for (from, to) in [(base, collar), (collar, tip)] {
        graph.add_edge(from, to, TransportEdge::new(0.5));
        graph.add_edge(to, from, TransportEdge::new(0.5).with_transporter(0.01));
    }
    // Seed reserves
    graph.initialize_nutrients_balanced(3.0, 2.5, 3.0);
    graph
}

/// A minimal growing shoot without a root: base internode + apical meristem
/// Used for testing the dynamic growth simulation.
pub fn growing_apex_2_node(params: SimulationParams) -> PlantGraph {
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

    // Forward edge (downward auxin transport from apex)
    graph.add_edge(apex, base, TransportEdge::new(1.0));
    // Reverse edge (weak backflow / diffusion)
    graph.add_edge(base, apex, TransportEdge::new(1.0).with_transporter(0.01));

    graph
}

/// =============================================================================
/// PARAMETERIZED GRAPH GENERATORS (for exploration)
/// =============================================================================

/// Generate a random tree-like plant graph with given parameters.
/// 
/// Parameters:
/// - n_levels: number of branching levels
/// - branching_factor: average number of children per node (stochastic)
/// - params: simulation parameters
/// - seed: random seed for reproducibility
pub fn generate_random_tree(
    n_levels: usize,
    branching_factor: usize,
    params: SimulationParams,
    seed: u64,
) -> PlantGraph {
    let mut rng = StdRng::seed_from_u64(seed);
    let mut graph = PlantGraph::new(params);

    // Root at bottom
    let root = graph.add_node(
        TissueNode::new("root", TissueType::Root, [0.0, 0.0, -1.0]).with_degradation(0.2),
    );

    // Build levels
    let mut prev_level = vec![root];

    for level in 0..n_levels {
        let mut current_level = Vec::new();
        let z = level as f64;

        for parent in &prev_level {
            // Stochastic number of children
            let n_children = rng.gen_range(1..=branching_factor.max(1));

            for child_i in 0..n_children {
                // Random horizontal position
                let angle = rng.gen_range(0.0..2.0 * std::f64::consts::PI);
                let radius = if level == n_levels - 1 {
                    0.5 + rng.gen_range(0.0..1.5)
                } else {
                    rng.gen_range(0.0..0.5)
                };
                let x = radius * angle.cos();
                let y = radius * angle.sin();

                // Shoot tips sit at the top; everything between them and the root is stem
                let (tissue_type, production, label) = if level == n_levels - 1 && child_i == 0 {
                    (
                        TissueType::Meristem,
                        1.0,
                        format!("meristem_L{}_{}", level, child_i),
                    )
                } else if level == n_levels - 1 {
                    (
                        TissueType::LeafPrimordium,
                        0.0,
                        format!("leaf_L{}_{}", level, child_i),
                    )
                } else {
                    (
                        TissueType::Internode,
                        0.0,
                        format!("internode_L{}_{}", level, child_i),
                    )
                };

                let child = graph.add_node(
                    TissueNode::new(&label, tissue_type, [x, y, z])
                        .with_production(production)
                        .with_auxin(if production > 0.0 { production } else { 0.0 }),
                );

                let parent_pos = graph.graph[*parent].position;
                let dx = x - parent_pos[0];
                let dy = y - parent_pos[1];
                let dz = z - parent_pos[2];
                let length = (dx * dx + dy * dy + dz * dz).sqrt().max(0.1);

                // Forward edge
                graph.add_edge(
                    *parent,
                    child,
                    TransportEdge::new(length).with_transporter(0.1),
                );
                // Weak reverse edge for bidirectional diffusion
                graph.add_edge(
                    child,
                    *parent,
                    TransportEdge::new(length).with_transporter(0.01),
                );

                current_level.push(child);
            }
        }

        prev_level = current_level;
    }

    // Initialize nutrients
    graph.initialize_nutrients_balanced(5.0, 2.0, 3.0);

    graph
}

/// Generate a regular binary tree (deterministic, for reproducible tests)
pub fn generate_binary_tree(n_levels: usize, params: SimulationParams) -> PlantGraph {
    let mut graph = PlantGraph::new(params);

    let root = graph.add_node(
        TissueNode::new("root", TissueType::Root, [0.0, 0.0, -1.0]).with_degradation(0.2),
    );

    build_binary_level(&mut graph, root, n_levels, 0);
    graph.initialize_nutrients_balanced(5.0, 2.0, 3.0);
    graph
}

fn build_binary_level(
    graph: &mut PlantGraph,
    parent: NodeIndex,
    max_levels: usize,
    current_level: usize,
) {
    if current_level >= max_levels {
        return;
    }

    let parent_pos = graph.graph[parent].position;
    let z = current_level as f64;

    for side in 0..2 {
        let angle = if side == 0 { -0.5 } else { 0.5 };
        let x = parent_pos[0] + angle * (current_level as f64 + 1.0);
        let y = parent_pos[1];

        let (tissue_type, production, degradation, label) = if current_level == max_levels - 1 && side == 0 {
            (
                TissueType::Meristem,
                2.0,
                0.05,
                format!("meristem_{}_{}", current_level, side),
            )
        } else if current_level == max_levels - 1 {
            (
                TissueType::LeafPrimordium,
                0.0,
                0.3,
                format!("leaf_{}_{}", current_level, side),
            )
        } else {
            (
                TissueType::Internode,
                0.0,
                0.02,
                format!("internode_{}_{}", current_level, side),
            )
        };

        let child = graph.add_node(
            TissueNode::new(&label, tissue_type, [x, y, z])
                .with_production(production)
                .with_auxin(production)
                .with_degradation(degradation),
        );

        let dx = x - parent_pos[0];
        let dy = y - parent_pos[1];
        let dz = z - parent_pos[2];
        let length = (dx * dx + dy * dy + dz * dz).sqrt().max(0.1);

        graph.add_edge(
            parent,
            child,
            TransportEdge::new(length).with_transporter(0.1),
        );
        graph.add_edge(
            child,
            parent,
            TransportEdge::new(length).with_transporter(0.01),
        );

        build_binary_level(graph, child, max_levels, current_level + 1);
    }
}

/// Generate a grid-like tissue graph (for 2D tissue simulation)
/// width x height nodes connected to 4 nearest neighbors.
pub fn generate_grid_tissue(
    width: usize,
    height: usize,
    params: SimulationParams,
) -> PlantGraph {
    let mut graph = PlantGraph::new(params);

    // Create nodes
    let mut node_grid: Vec<Vec<NodeIndex>> = Vec::with_capacity(height);
    for y in 0..height {
        let mut row = Vec::with_capacity(width);
        for x in 0..width {
            let tissue_type = if y == height - 1 {
                TissueType::Meristem // Top row = meristem
            } else if y == 0 {
                TissueType::Root // Bottom row = root
            } else {
                TissueType::Internode
            };

            let production = if y == height - 1 { 1.0 } else { 0.0 };
            let degradation = if y == 0 { 0.3 } else { 0.05 };

            let node = graph.add_node(
                TissueNode::new(
                    &format!("cell_{}_{}", x, y),
                    tissue_type,
                    [x as f64, 0.0, y as f64], // rows are stacked along z, the vertical axis
                )
                .with_production(production)
                .with_auxin(production)
                .with_degradation(degradation),
            );
            row.push(node);
        }
        node_grid.push(row);
    }

    // Connect neighbors (4-connected grid)
    for y in 0..height {
        for x in 0..width {
            let node = node_grid[y][x];

            // Right neighbor
            if x + 1 < width {
                let right = node_grid[y][x + 1];
                graph.add_edge(node, right, TransportEdge::new(1.0));
                graph.add_edge(right, node, TransportEdge::new(1.0));
            }
            // Up neighbor
            if y + 1 < height {
                let up = node_grid[y + 1][x];
                graph.add_edge(node, up, TransportEdge::new(1.0));
                graph.add_edge(up, node, TransportEdge::new(1.0));
            }
        }
    }

    graph.initialize_nutrients_balanced(5.0, 2.0, 3.0);
    graph
}

// =============================================================================
// UNIT TESTS
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_linear_3_node() {
        let graph = linear_3_node(SimulationParams::default_canalization());
        assert_eq!(graph.node_count(), 3);
        assert_eq!(graph.edge_count(), 4); // 2 forward + 2 reverse
    }

    #[test]
    fn test_y_shaped_5_node() {
        let graph = y_shaped_5_node(SimulationParams::default_canalization());
        assert_eq!(graph.node_count(), 5);
        assert!(graph.edge_count() >= 6);
    }

    #[test]
    fn test_apical_bud_7_node() {
        let graph = apical_bud_7_node(SimulationParams::default_canalization());
        assert_eq!(graph.node_count(), 7); // apex + stem + 4 primordia + base
    }

    #[test]
    fn test_generate_binary_tree() {
        let graph = generate_binary_tree(3, SimulationParams::default_canalization());
        assert!(graph.node_count() >= 7); // 1 + 2 + 4
    }

    #[test]
    fn test_generate_grid_tissue() {
        let graph = generate_grid_tissue(3, 3, SimulationParams::default_canalization());
        assert_eq!(graph.node_count(), 9);
        assert!(graph.edge_count() >= 12); // 3*2 horizontal + 3*2 vertical
    }

    #[test]
    fn test_random_tree_deterministic_with_seed() {
        let p = SimulationParams::default_canalization();
        let g1 = generate_random_tree(3, 2, p, 12345);
        let g2 = generate_random_tree(3, 2, p, 12345);
        assert_eq!(g1.node_count(), g2.node_count());
        assert_eq!(g1.edge_count(), g2.edge_count());
    }

    #[test]
    fn test_growing_root_2_node() {
        let graph = growing_root_2_node(SimulationParams::default_canalization());
        assert_eq!(graph.node_count(), 2);
        assert_eq!(graph.edge_count(), 2); // 1 forward + 1 reverse

        // Should have one Root and one Meristem
        let n_roots = graph.graph.node_indices()
            .filter(|&i| graph.graph[i].tissue_type == TissueType::Root)
            .count();
        let n_meristems = graph.graph.node_indices()
            .filter(|&i| graph.graph[i].tissue_type == TissueType::Meristem)
            .count();
        assert_eq!(n_roots, 1, "Should have 1 root base node");
        assert_eq!(n_meristems, 1, "Should have 1 root meristem node");
    }
}
