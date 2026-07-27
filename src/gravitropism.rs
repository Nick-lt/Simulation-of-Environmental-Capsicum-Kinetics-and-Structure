use crate::graph::PlantGraph;

/// Default gravity vector (downward along negative Z)
pub const DEFAULT_GRAVITY: [f64; 3] = [0.0, 0.0, -1.0];

/// Compute per-edge gravitropic modulation factors for PIN polarization.
///
/// Each edge's direction is compared to the gravity vector.
/// Edges aligned with gravity (pointing downward) get enhanced transporter
/// reinforcement; edges against gravity get suppressed.
///
/// Returns a vector of modulation factors `m_ij` in [0, 2] indexed by EdgeIndex.
pub fn compute_gravitropic_factors(
    graph: &PlantGraph,
    gravity: &[f64; 3],
    sensitivity: f64,
) -> Vec<f64> {
    let n_edges = graph.edge_count();
    let mut factors = vec![1.0; n_edges];
    if sensitivity <= 0.0 {
        return factors;
    }

    for edge_idx in graph.graph.edge_indices() {
        let (src, tgt) = graph.graph.edge_endpoints(edge_idx).unwrap();
        let src_pos = graph.graph[src].position;
        let tgt_pos = graph.graph[tgt].position;

        let dir = [
            tgt_pos[0] - src_pos[0],
            tgt_pos[1] - src_pos[1],
            tgt_pos[2] - src_pos[2],
        ];
        let dir_len = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2])
            .sqrt()
            .max(0.001);

        let cos_theta = (dir[0] * gravity[0] + dir[1] * gravity[1] + dir[2] * gravity[2]) / dir_len;
        let modulation = 1.0 + sensitivity * cos_theta;
        factors[edge_idx.index()] = modulation.clamp(0.0, 2.0);
    }

    factors
}

/// Compute gravitropic growth direction correction (negative gravitropism).
///
/// The shoot bends away from gravity: the new growth direction combines
/// the current direction with an upward correction perpendicular to the axis.
///
/// `sensitivity` controls how strongly the shoot responds (0 = no response).
pub fn gravitropic_growth_direction(
    current_dir: &[f64; 3],
    gravity: &[f64; 3],
    sensitivity: f64,
) -> [f64; 3] {
    if sensitivity <= 0.0 {
        return [current_dir[0], current_dir[1], current_dir[2]];
    }

    let dir_len = (current_dir[0] * current_dir[0]
        + current_dir[1] * current_dir[1]
        + current_dir[2] * current_dir[2])
        .sqrt()
        .max(0.001);
    let nd = [
        current_dir[0] / dir_len,
        current_dir[1] / dir_len,
        current_dir[2] / dir_len,
    ];

    // Component of gravity perpendicular to growth direction
    let grav_dot = nd[0] * gravity[0] + nd[1] * gravity[1] + nd[2] * gravity[2];
    let perp = [
        gravity[0] - grav_dot * nd[0],
        gravity[1] - grav_dot * nd[1],
        gravity[2] - grav_dot * nd[2],
    ];

    // Negative gravitropism: bend away from gravity
    // new_dir = current_dir - sensitivity * gravity_perp
    // (subtracting gravity_perp adds an upward component)
    let new_dir = [
        nd[0] - sensitivity * perp[0],
        nd[1] - sensitivity * perp[1],
        nd[2] - sensitivity * perp[2],
    ];

    let new_len = (new_dir[0] * new_dir[0] + new_dir[1] * new_dir[1] + new_dir[2] * new_dir[2])
        .sqrt()
        .max(0.001);
    [new_dir[0] / new_len, new_dir[1] / new_len, new_dir[2] / new_len]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::{PlantGraph, SimulationParams, TissueNode, TissueType, TransportEdge};

    fn make_test_graph() -> PlantGraph {
        let mut graph = PlantGraph::new(SimulationParams::default_canalization());
        let n0 = graph.add_node(TissueNode::new("top", TissueType::Internode, [0.0, 0.0, 2.0]));
        let n1 = graph.add_node(TissueNode::new("bot", TissueType::Internode, [0.0, 0.0, 0.0]));
        let n2 = graph.add_node(TissueNode::new("side", TissueType::Internode, [2.0, 0.0, 2.0]));
        graph.add_edge(n0, n1, TransportEdge::new(2.0)); // downward edge
        graph.add_edge(n1, n0, TransportEdge::new(2.0)); // upward edge
        graph.add_edge(n0, n2, TransportEdge::new(2.0)); // horizontal edge
        graph
    }

    #[test]
    fn test_gravitropic_factors_zero_sensitivity() {
        let graph = make_test_graph();
        let factors = compute_gravitropic_factors(&graph, &DEFAULT_GRAVITY, 0.0);
        for f in &factors {
            assert!((*f - 1.0).abs() < 1e-10, "Expected 1.0 at zero sensitivity");
        }
    }

    #[test]
    fn test_gravitropic_factors_downward_boosted() {
        let graph = make_test_graph();
        let factors = compute_gravitropic_factors(&graph, &DEFAULT_GRAVITY, 0.5);
        // Edge 0: top->bot is downward ([0,0,-2]), cos_theta = 1 → factor = 1.5
        assert!((factors[0] - 1.5).abs() < 0.01,
            "Downward edge should be boosted, got {}", factors[0]);
        // Edge 1: bot->top is upward ([0,0,2]), cos_theta = -1 → factor = 0.5
        assert!((factors[1] - 0.5).abs() < 0.01,
            "Upward edge should be suppressed, got {}", factors[1]);
        // Edge 2: horizontal, cos_theta ≈ 0 → factor ≈ 1.0
        assert!((factors[2] - 1.0).abs() < 0.01,
            "Horizontal edge should be unchanged, got {}", factors[2]);
    }

    #[test]
    fn test_gravitropic_growth_direction_upward() {
        // A horizontal shoot gets an upward bend
        let dir = [1.0, 0.0, 0.0];
        let corrected = gravitropic_growth_direction(&dir, &DEFAULT_GRAVITY, 0.3);
        // Z component should be positive (bending upward)
        assert!(corrected[2] > 0.0,
            "Horizontal shoot should bend upward, got z={}", corrected[2]);
        // Should still be unit-ish
        let len = (corrected[0] * corrected[0] + corrected[1] * corrected[1] + corrected[2] * corrected[2])
            .sqrt();
        assert!((len - 1.0).abs() < 0.01, "Direction should be unit, got {}", len);
    }

    #[test]
    fn test_gravitropic_growth_direction_vertical() {
        // A vertical shoot stays vertical
        let dir = [0.0, 0.0, 1.0];
        let corrected = gravitropic_growth_direction(&dir, &DEFAULT_GRAVITY, 0.5);
        assert!(corrected[2] > 0.0, "Upward shoot should stay upward");
        assert!(corrected[0].abs() < 0.01, "No lateral drift for vertical shoot");
    }
}
