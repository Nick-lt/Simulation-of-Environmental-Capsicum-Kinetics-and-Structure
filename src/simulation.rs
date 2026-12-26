use crate::feedback::FeedbackFunction;
use crate::graph::PlantGraph;
use petgraph::graph::EdgeIndex;
use petgraph::visit::EdgeRef;

/// =============================================================================
/// SIMULATION STATE VECTOR
/// =============================================================================
/// The coupled ODE system state is organized as:
/// [C_0, C_1, ..., C_{n-1}, T_0, T_1, ..., T_{m-1}]
/// where C_i are node auxin concentrations and T_j are edge transporter strengths.

#[derive(Clone)]
pub struct StateVector {
    pub data: Vec<f64>,
    pub n_nodes: usize,
    pub n_edges: usize,
    /// For every edge i→j the position of the active edge j→i, if there is one
    reverse: Vec<Option<EdgeIndex>>,
}

impl StateVector {
    pub fn from_graph(graph: &PlantGraph) -> Self {
        // Edges are never removed from a PlantGraph, so node and edge indices are
        // contiguous and edge e always lives at position n_nodes + e.
        let data = graph
            .graph
            .node_weights()
            .map(|n| n.auxin)
            .chain(graph.graph.edge_weights().map(|e| e.transporter_strength))
            .collect();
        let reverse = graph
            .graph
            .edge_indices()
            .map(|e| {
                let (src, tgt) = graph.graph.edge_endpoints(e).unwrap();
                graph
                    .graph
                    .edges_connecting(tgt, src)
                    .find(|r| r.weight().active)
                    .map(|r| r.id())
            })
            .collect();
        Self { data, n_nodes: graph.node_count(), n_edges: graph.edge_count(), reverse }
    }

    fn with_data(&self, data: Vec<f64>) -> Self {
        Self { data, n_nodes: self.n_nodes, n_edges: self.n_edges, reverse: self.reverse.clone() }
    }

    pub fn node_concentration(&self, node_idx: usize) -> f64 {
        self.data[node_idx]
    }

    pub fn edge_transporter(&self, edge_idx: EdgeIndex) -> f64 {
        self.data[self.n_nodes + edge_idx.index()]
    }

    pub fn get_node_slice(&self) -> &[f64] {
        &self.data[0..self.n_nodes]
    }

    pub fn get_edge_slice(&self) -> &[f64] {
        &self.data[self.n_nodes..]
    }
}

/// =============================================================================
/// AUXIN FLUX COMPUTATION
/// =============================================================================

/// Shortest link length used for diffusion, avoids a singular conductance.
const MIN_LENGTH: f64 = 0.1;

/// Net auxin flux from node i to node j (Mitchison 1981):
///
///   f_ij = T_ij·C_i − T_ji·C_j + (D/L)·(C_i − C_j)
///
/// T_ij stands for the PIN efflux carriers on the side of cell i that faces j. They
/// pump auxin out of cell i at a rate that depends on C_i only, so unlike diffusion
/// polar transport can run against a concentration gradient.
pub fn compute_flux(c_i: f64, c_j: f64, t_ij: f64, t_ji: f64, diffusion_coefficient: f64, length: f64) -> f64 {
    t_ij * c_i - t_ji * c_j + diffusion_coefficient / length.max(MIN_LENGTH) * (c_i - c_j)
}

/// How unevenly transporters are distributed among links: the Gini coefficient of
/// the non-zero strengths. 0 = all links equal (no canalization), → 1 = transport
/// concentrated in few links.
///
/// (The strongest-minus-second measure used earlier is ~0 for a perfect vein made of
/// several equally strong segments, i.e. exactly when canalization has succeeded.)
pub fn canalization_index(strengths: &[f64]) -> f64 {
    let mut v: Vec<f64> = strengths.iter().copied().filter(|&t| t > 0.0).collect();
    let sum: f64 = v.iter().sum();
    if v.len() < 2 || sum < 1e-9 {
        return 0.0;
    }
    v.sort_by(f64::total_cmp);
    let n = v.len() as f64;
    let weighted: f64 = v.iter().enumerate().map(|(i, t)| (i as f64 + 1.0) * t).sum();
    (2.0 * weighted / (n * sum) - (n + 1.0) / n).max(0.0)
}

/// =============================================================================
/// ODE RIGHT-HAND SIDE (derivatives)
/// =============================================================================

/// Compute the full derivative vector d/dt [C, T]
/// 
/// For each node i:
///   dC_i/dt = Σ_j f_ji + P_i − λ_i·C_i        (f = net flux, see `compute_flux`)
///
/// For each edge (i→j):
///   dT_ij/dt = α·g(f_ij)·m_ij·(1 − T_ij/T_max) − β·T_ij
///
/// where g is the nonlinear feedback function with activation threshold (only flux
/// along the edge direction reinforces it) and m_ij is an optional gravitropic
/// modulation factor.
pub fn compute_derivatives(
    graph: &PlantGraph,
    state: &StateVector,
    feedback: FeedbackFunction,
    gravitropic_factors: Option<&[f64]>,
) -> Vec<f64> {
    let n_nodes = state.n_nodes;
    let n_edges = state.n_edges;
    let mut deriv = vec![0.0; n_nodes + n_edges];

    for edge_idx in graph.graph.edge_indices() {
        let edge = &graph.graph[edge_idx];
        if !edge.active {
            continue;
        }
        let (src, tgt) = graph.graph.edge_endpoints(edge_idx).unwrap();
        let c_i = state.node_concentration(src.index());
        let c_j = state.node_concentration(tgt.index());
        let t_ij = state.edge_transporter(edge_idx);
        let reverse = state.reverse[edge_idx.index()];
        let t_ji = reverse.map_or(0.0, |r| state.edge_transporter(r));

        let flux = compute_flux(c_i, c_j, t_ij, t_ji, edge.diffusion_coefficient, edge.length);

        // A link stored as a pair of opposite edges has one net flux: apply it once.
        if reverse.is_none_or(|r| edge_idx < r) {
            deriv[src.index()] -= flux;
            deriv[tgt.index()] += flux;
        }

        let mut g_val = feedback.eval(flux.max(0.0));
        if let Some(factors) = gravitropic_factors {
            g_val *= factors[edge_idx.index()];
        }
        let saturation = (1.0 - t_ij / edge.max_capacity).max(0.0);
        deriv[n_nodes + edge_idx.index()] =
            graph.params.alpha * g_val * saturation - graph.params.beta * t_ij;
    }

    // --- Add production and degradation terms for nodes ---
    for (i, node) in graph.graph.node_weights().enumerate() {
        let stress = node.nutrient_stress_factor;
        let eff_production = node.production_rate * stress;
        let eff_degradation = node.degradation_rate * (2.0 - stress);
        deriv[i] += eff_production - eff_degradation * state.node_concentration(i);
    }

    deriv
}

/// =============================================================================
/// RK4 SOLVER
/// =============================================================================

/// Perform one RK4 integration step on the full coupled system.
/// Returns new state vector.
pub fn rk4_step(
    graph: &PlantGraph,
    state: &StateVector,
    feedback: FeedbackFunction,
    dt: f64,
    gravitropic_factors: Option<&[f64]>,
) -> Vec<f64> {
    let shifted = |k: &[f64], h: f64| {
        state.with_data(state.data.iter().zip(k).map(|(s, k)| s + h * k).collect())
    };
    let k1 = compute_derivatives(graph, state, feedback, gravitropic_factors);
    let k2 = compute_derivatives(graph, &shifted(&k1, dt * 0.5), feedback, gravitropic_factors);
    let k3 = compute_derivatives(graph, &shifted(&k2, dt * 0.5), feedback, gravitropic_factors);
    let k4 = compute_derivatives(graph, &shifted(&k3, dt), feedback, gravitropic_factors);

    // y_new = y + dt/6 * (k1 + 2*k2 + 2*k3 + k4)
    let mut new_state: Vec<f64> = (0..state.data.len())
        .map(|i| state.data[i] + dt / 6.0 * (k1[i] + 2.0 * k2[i] + 2.0 * k3[i] + k4[i]))
        .collect();

    // Enforce non-negativity (concentrations and transporters can't go negative)
    for v in &mut new_state {
        *v = v.max(0.0);
    }

    new_state
}

/// =============================================================================
/// SIMULATION RUNNER
/// =============================================================================

pub struct SimulationResult {
    /// Time points
    pub times: Vec<f64>,
    /// State vectors at each time point [time][state_variable]
    pub states: Vec<Vec<f64>>,
    /// Number of nodes at each step (uniform for static, varying for growth)
    pub step_n_nodes: Vec<usize>,
    /// Number of edges at each step
    pub step_n_edges: Vec<usize>,
}

impl SimulationResult {
    pub(crate) fn new() -> Self {
        Self { times: vec![], states: vec![], step_n_nodes: vec![], step_n_edges: vec![] }
    }

    pub(crate) fn record(&mut self, time: f64, state: &StateVector) {
        self.times.push(time);
        self.states.push(state.data.clone());
        self.step_n_nodes.push(state.n_nodes);
        self.step_n_edges.push(state.n_edges);
    }

    /// Copy the last recorded state into the graph it was computed for.
    pub fn write_final_state(&self, graph: &mut PlantGraph) {
        let last = self.states.last().expect("a result always holds the initial state");
        assert_eq!(last.len(), graph.node_count() + graph.edge_count(), "result belongs to another graph");
        for (node, &c) in graph.graph.node_weights_mut().zip(last) {
            node.auxin = c;
        }
        let n = graph.node_count();
        for (edge, &t) in graph.graph.edge_weights_mut().zip(&last[n..]) {
            edge.transporter_strength = t;
        }
    }

    /// Number of nodes at a specific time step
    pub fn n_nodes(&self, step: usize) -> usize {
        self.step_n_nodes[step]
    }

    /// Number of edges at a specific time step
    pub fn n_edges(&self, step: usize) -> usize {
        self.step_n_edges[step]
    }

    /// Final number of nodes
    pub fn final_n_nodes(&self) -> usize {
        *self.step_n_nodes.last().unwrap_or(&0)
    }

    /// Final number of edges
    pub fn final_n_edges(&self) -> usize {
        *self.step_n_edges.last().unwrap_or(&0)
    }

    /// Get concentration of node at time step t
    pub fn node_concentration(&self, time_step: usize, node_idx: usize) -> f64 {
        self.states[time_step][node_idx]
    }

    /// Get transporter strength of edge at time step t (by petgraph EdgeIndex)
    pub fn edge_transporter(&self, time_step: usize, edge_idx: EdgeIndex) -> f64 {
        self.states[time_step][self.step_n_nodes[time_step] + edge_idx.index()]
    }

    /// Get node concentrations at time step t
    pub fn node_concentrations(&self, time_step: usize) -> &[f64] {
        &self.states[time_step][0..self.step_n_nodes[time_step]]
    }

    /// Get edge transporters at time step t
    pub fn edge_transporters(&self, time_step: usize) -> &[f64] {
        &self.states[time_step][self.step_n_nodes[time_step]..]
    }

    /// Indices of the edges that form canals at `time_step`: those within
    /// `threshold_ratio` of the strongest one. Empty when transporters are spread
    /// evenly (strongest edge below 1.5 times the mean), i.e. nothing has canalized.
    pub fn check_canalization(&self, time_step: usize, threshold_ratio: f64) -> Vec<usize> {
        let edges = self.edge_transporters(time_step);
        let live: Vec<f64> = edges.iter().copied().filter(|&t| t > 0.0).collect();
        let max_t = live.iter().fold(0.0f64, |a, &b| a.max(b));
        let mean = live.iter().sum::<f64>() / live.len().max(1) as f64;
        // In a pair of opposite edges only one can win, so even a perfectly polar
        // chain has max/mean ≈ 2; allow some slack below that.
        if max_t < 1e-6 || max_t < 1.5 * mean {
            return vec![];
        }
        (0..edges.len()).filter(|&i| edges[i] >= max_t * threshold_ratio).collect()
    }
}

/// Number of integration steps; tolerant to rounding of total_time / dt.
pub(crate) fn step_count(total_time: f64, dt: f64) -> usize {
    (total_time / dt - 1e-9).ceil().max(0.0) as usize
}

/// Run full simulation with given parameters and feedback function.
/// The initial and the final state are always recorded.
pub fn run_simulation(
    graph: &PlantGraph,
    feedback: FeedbackFunction,
) -> SimulationResult {
    let params = graph.params;
    let n_steps = step_count(params.total_time, params.dt);
    let every = params.export_interval.max(1);

    let mut state = StateVector::from_graph(graph);
    let mut result = SimulationResult::new();
    result.record(0.0, &state);

    for step in 1..=n_steps {
        state.data = rk4_step(graph, &state, feedback, params.dt, None);
        if step % every == 0 || step == n_steps {
            result.record(step as f64 * params.dt, &state);
        }
    }
    result
}

/// Write final state back to graph (for in-place usage)
pub fn write_state_to_graph(graph: &mut PlantGraph, state: &StateVector) {
    for (i, node) in graph.graph.node_weights_mut().enumerate() {
        node.auxin = state.node_concentration(i);
    }
    for edge_idx in graph.graph.edge_indices() {
        graph.graph[edge_idx].transporter_strength = state.edge_transporter(edge_idx);
    }
}

/// Run simulation and update graph in-place (final state only)
pub fn run_simulation_inplace(graph: &mut PlantGraph, feedback: FeedbackFunction) {
    run_simulation(graph, feedback).write_final_state(graph);
}

// =============================================================================
// UNIT TESTS
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::{SimulationParams, TissueNode, TransportEdge, TissueType, PlantGraph};

    fn make_simple_3_node_graph() -> PlantGraph {
        let mut graph = PlantGraph::new(SimulationParams::default_canalization());

        let n0 = graph.add_node(
            TissueNode::new("source", TissueType::Meristem, [0.0, 0.0, 1.0])
                .with_production(1.0)
                .with_auxin(1.0),
        );
        let n1 = graph.add_node(
            TissueNode::new("mid", TissueType::Internode, [0.0, 0.0, 0.0]).with_auxin(0.0),
        );
        let n2 = graph.add_node(
            TissueNode::new("sink", TissueType::LeafPrimordium, [0.0, 0.0, -1.0])
                .with_degradation(0.5),
        );

        graph.add_edge(n0, n1, TransportEdge::new(1.0));
        graph.add_edge(n1, n2, TransportEdge::new(1.0));

        graph
    }

    #[test]
    fn test_flux_computation() {
        // polar 2.0·1.0 + diffusion 0.5/2·(1.0 − 0.0)
        assert!((compute_flux(1.0, 0.0, 2.0, 0.0, 0.5, 2.0) - 2.25).abs() < 1e-10);
        // opposite pumps of equal strength cancel at equal concentration
        assert!(compute_flux(0.5, 0.5, 2.0, 2.0, 0.5, 1.0).abs() < 1e-10);
        // polar transport runs against the gradient
        assert!(compute_flux(0.5, 1.0, 2.0, 0.0, 0.1, 1.0) > 0.0);
    }

    #[test]
    fn test_transport_conserves_auxin() {
        // no production, no degradation: transport alone must keep the total
        let mut graph = crate::preset_graphs::y_shaped_5_node(SimulationParams::default_canalization());
        for n in graph.graph.node_weights_mut() {
            n.production_rate = 0.0;
            n.degradation_rate = 0.0;
        }
        let before = graph.total_auxin();
        run_simulation_inplace(&mut graph, FeedbackFunction::default());
        assert!((graph.total_auxin() - before).abs() < 1e-9);
    }

    #[test]
    fn test_state_vector_construction() {
        let graph = make_simple_3_node_graph();
        let state = StateVector::from_graph(&graph);

        assert_eq!(state.n_nodes, 3);
        assert_eq!(state.n_edges, 2);
        assert_eq!(state.data.len(), 5);

        // Check node concentrations
        assert!((state.node_concentration(0) - 1.0).abs() < 1e-10);
        assert!((state.node_concentration(1) - 0.0).abs() < 1e-10);
        assert!((state.node_concentration(2) - 0.0).abs() < 1e-10);
    }

    #[test]
    fn test_derivatives_structure() {
        let graph = make_simple_3_node_graph();
        let state = StateVector::from_graph(&graph);
        let feedback = FeedbackFunction::Quadratic { k: 0.3 };
        let deriv = compute_derivatives(&graph, &state, feedback, None);

        assert_eq!(deriv.len(), 5); // 3 nodes + 2 edges

        // Source node should have positive derivative (production)
        assert!(deriv[0] > 0.0);

        // Sink node should have near-zero or negative derivative (degradation balances influx)
        // This is approximate since initial T_ij is small
    }

    #[test]
    fn test_rk4_preserves_non_negativity() {
        let graph = make_simple_3_node_graph();
        let state = StateVector::from_graph(&graph);
        let feedback = FeedbackFunction::Quadratic { k: 0.3 };
        let new_state = rk4_step(&graph, &state, feedback, 0.01, None);

        // All values should be non-negative
        for v in &new_state {
            assert!(*v >= 0.0, "RK4 produced negative value: {}", v);
        }
    }

    #[test]
    fn test_full_simulation_runs() {
        let graph = make_simple_3_node_graph();
        let feedback = FeedbackFunction::Quadratic { k: 0.3 };
        let result = run_simulation(&graph, feedback);

        assert!(!result.times.is_empty());
        assert!(!result.states.is_empty());

        // Final time should be close to total_time
        let final_time = *result.times.last().unwrap();
        assert!(final_time <= graph.params.total_time + graph.params.dt);
    }
}
