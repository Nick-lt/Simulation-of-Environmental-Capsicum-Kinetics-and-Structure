use crate::feedback::FeedbackFunction;
use crate::graph::PlantGraph;
use petgraph::graph::EdgeIndex;

/// =============================================================================
/// SIMULATION STATE VECTOR
/// =============================================================================
/// The coupled ODE system state is organized as:
/// [C_0, C_1, ..., C_{n-1}, T_0, T_1, ..., T_{m-1}]
/// where C_i are node auxin concentrations and T_j are edge transporter strengths.

pub struct StateVector {
    pub data: Vec<f64>,
    pub n_nodes: usize,
    pub n_edges: usize,
    /// Mapping from edge index to position in state vector
    pub edge_to_idx: Vec<usize>,
    /// Mapping from state vector position to edge index
    pub idx_to_edge: Vec<EdgeIndex>,
}

impl StateVector {
    pub fn from_graph(graph: &PlantGraph) -> Self {
        let n_nodes = graph.node_count();
        let n_edges = graph.edge_count();
        let total = n_nodes + n_edges;
        let mut data = vec![0.0; total];

        // Fill node concentrations
        for (i, node) in graph.graph.node_weights().enumerate() {
            data[i] = node.auxin;
        }

        // Fill edge transporters and build mapping
        let mut edge_to_idx = vec![0; n_edges];
        let mut idx_to_edge = vec![EdgeIndex::new(0); n_edges];

        for (edge_idx, edge) in graph.graph.edge_indices().enumerate() {
            let state_idx = n_nodes + edge_idx;
            data[state_idx] = graph.graph[edge].transporter_strength;
            edge_to_idx[edge.index()] = state_idx;
            idx_to_edge[edge_idx] = edge;
        }

        Self {
            data,
            n_nodes,
            n_edges,
            edge_to_idx,
            idx_to_edge,
        }
    }

    pub fn node_concentration(&self, node_idx: usize) -> f64 {
        self.data[node_idx]
    }

    pub fn edge_transporter(&self, edge_idx: EdgeIndex) -> f64 {
        let state_idx = self.edge_to_idx[edge_idx.index()];
        self.data[state_idx]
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

/// Compute flux f_ij through an edge from node i to node j.
/// f_ij = T_ij * (C_i - C_j) + D * (C_i - C_j)
///      = (T_ij + D) * (C_i - C_j)
pub fn compute_flux(
    c_i: f64,
    c_j: f64,
    transporter_strength: f64,
    diffusion_coefficient: f64,
    _length: f64,
) -> f64 {
    let effective_conductivity = transporter_strength + diffusion_coefficient;
    effective_conductivity * (c_i - c_j)
}

/// =============================================================================
/// ODE RIGHT-HAND SIDE (derivatives)
/// =============================================================================

/// Compute the full derivative vector d/dt [C, T]
/// 
/// For each node i:
///   dC_i/dt = Σ_j (f_{ji} - f_{ij}) + P_i - λ_i * C_i
/// 
/// For each edge (i→j):
///   dT_ij/dt = α * g(f_ij) * m_ij - β * T_ij
///
/// where g is the nonlinear feedback function with activation threshold,
/// and m_ij is an optional gravitropic modulation factor.
pub fn compute_derivatives(
    graph: &PlantGraph,
    state: &StateVector,
    feedback: FeedbackFunction,
    gravitropic_factors: Option<&[f64]>,
) -> Vec<f64> {
    let n_nodes = state.n_nodes;
    let n_edges = state.n_edges;
    let mut deriv = vec![0.0; n_nodes + n_edges];

    // --- Compute edge fluxes and their contributions ---
    for edge_idx in graph.graph.edge_indices() {
        let (src, tgt) = graph.graph.edge_endpoints(edge_idx).unwrap();
        let edge = &graph.graph[edge_idx];
        let c_i = state.node_concentration(src.index());
        let c_j = state.node_concentration(tgt.index());
        let t_ij = state.edge_transporter(edge_idx);

        let flux = compute_flux(c_i, c_j, t_ij, edge.diffusion_coefficient, edge.length);

        // Accumulate into node derivatives (influx - outflux)
        // f_ij flows from i to j, so:
        // - node i loses flux: -f_ij
        // - node j gains flux: +f_ij
        deriv[src.index()] -= flux;
        deriv[tgt.index()] += flux;

        // Edge derivative: dT_ij/dt = α * g(flux) * m_ij - β * T_ij
        // Only reinforce edge if flux is positive (aligned with edge direction)
        let mut g_val = feedback.eval(flux.max(0.0));
        if let Some(factors) = gravitropic_factors {
            g_val *= factors[edge_idx.index()];
        }
        let state_edge_idx = state.edge_to_idx[edge_idx.index()];
        deriv[state_edge_idx] = graph.params.alpha * g_val - graph.params.beta * t_ij;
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
    let n = state.data.len();

    // k1 = f(y)
    let k1 = compute_derivatives(graph, state, feedback, gravitropic_factors);

    // k2 = f(y + dt/2 * k1)
    let y_k2: Vec<f64> = state
        .data
        .iter()
        .zip(&k1)
        .map(|(s, k)| s + dt * 0.5 * k)
        .collect();
    let state_k2 = StateVector {
        data: y_k2,
        n_nodes: state.n_nodes,
        n_edges: state.n_edges,
        edge_to_idx: state.edge_to_idx.clone(),
        idx_to_edge: state.idx_to_edge.clone(),
    };
    let k2 = compute_derivatives(graph, &state_k2, feedback, gravitropic_factors);

    // k3 = f(y + dt/2 * k2)
    let y_k3: Vec<f64> = state
        .data
        .iter()
        .zip(&k2)
        .map(|(s, k)| s + dt * 0.5 * k)
        .collect();
    let state_k3 = StateVector {
        data: y_k3,
        n_nodes: state.n_nodes,
        n_edges: state.n_edges,
        edge_to_idx: state.edge_to_idx.clone(),
        idx_to_edge: state.idx_to_edge.clone(),
    };
    let k3 = compute_derivatives(graph, &state_k3, feedback, gravitropic_factors);

    // k4 = f(y + dt * k3)
    let y_k4: Vec<f64> = state
        .data
        .iter()
        .zip(&k3)
        .map(|(s, k)| s + dt * k)
        .collect();
    let state_k4 = StateVector {
        data: y_k4,
        n_nodes: state.n_nodes,
        n_edges: state.n_edges,
        edge_to_idx: state.edge_to_idx.clone(),
        idx_to_edge: state.idx_to_edge.clone(),
    };
    let k4 = compute_derivatives(graph, &state_k4, feedback, gravitropic_factors);

    // Combine: y_new = y + dt/6 * (k1 + 2*k2 + 2*k3 + k4)
    let mut new_state = vec![0.0; n];
    for i in 0..n {
        new_state[i] = state.data[i] + dt / 6.0 * (k1[i] + 2.0 * k2[i] + 2.0 * k3[i] + k4[i]);
    }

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
    /// Edge mapping (same for all steps since petgraph indices are stable)
    pub edge_to_idx: Vec<usize>,
    pub idx_to_edge: Vec<EdgeIndex>,
}

impl SimulationResult {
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
        let state_idx = self.edge_to_idx[edge_idx.index()];
        self.states[time_step][state_idx]
    }

    /// Get node concentrations at time step t
    pub fn node_concentrations(&self, time_step: usize) -> &[f64] {
        &self.states[time_step][0..self.step_n_nodes[time_step]]
    }

    /// Get edge transporters at time step t
    pub fn edge_transporters(&self, time_step: usize) -> &[f64] {
        &self.states[time_step][self.step_n_nodes[time_step]..]
    }

    /// Detect if canalization has occurred (discrete high-T edges)
    pub fn check_canalization(&self, time_step: usize, threshold_ratio: f64) -> Vec<usize> {
        let edge_data = self.edge_transporters(time_step);
        if edge_data.is_empty() {
            return vec![];
        }
        let max_t = edge_data.iter().fold(0.0f64, |a, &b| a.max(b));
        if max_t < 1e-6 {
            return vec![];
        }
        let threshold = max_t * threshold_ratio;
        edge_data
            .iter()
            .enumerate()
            .filter(|(_, &v)| v >= threshold)
            .map(|(i, _)| i)
            .collect()
    }
}

/// Run full simulation with given parameters and feedback function.
pub fn run_simulation(
    graph: &PlantGraph,
    feedback: FeedbackFunction,
) -> SimulationResult {
    let params = graph.params;
    let n_steps = (params.total_time / params.dt).ceil() as usize;
    let n_nodes = graph.node_count();
    let n_edges = graph.edge_count();

    let mut state = StateVector::from_graph(graph);
    let mut times = Vec::with_capacity(n_steps / params.export_interval.max(1) + 1);
    let mut states = Vec::with_capacity(n_steps / params.export_interval.max(1) + 1);
    let mut step_n_nodes = Vec::with_capacity(states.capacity());
    let mut step_n_edges = Vec::with_capacity(states.capacity());

    // Store initial state
    times.push(0.0);
    states.push(state.data.clone());
    step_n_nodes.push(n_nodes);
    step_n_edges.push(n_edges);

    for step in 0..n_steps {
        let new_data = rk4_step(graph, &state, feedback, params.dt, None);
        state.data = new_data;

        let t = (step + 1) as f64 * params.dt;

        // Export at intervals
        if (step + 1) % params.export_interval == 0 {
            times.push(t);
            states.push(state.data.clone());
            step_n_nodes.push(n_nodes);
            step_n_edges.push(n_edges);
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

/// Write final state back to graph (for in-place usage)
pub fn write_state_to_graph(graph: &mut PlantGraph, state: &StateVector) {
    for (i, node) in graph.graph.node_weights_mut().enumerate() {
        node.auxin = state.node_concentration(i);
    }
    for edge_idx in graph.graph.edge_indices() {
        let state_idx = state.edge_to_idx[edge_idx.index()];
        graph.graph[edge_idx].transporter_strength = state.data[state_idx];
    }
}

/// Run simulation and update graph in-place (final state only)
pub fn run_simulation_inplace(graph: &mut PlantGraph, feedback: FeedbackFunction) {
    let params = graph.params;
    let n_steps = (params.total_time / params.dt).ceil() as usize;

    let mut state = StateVector::from_graph(graph);

    for _step in 0..n_steps {
        let new_data = rk4_step(graph, &state, feedback, params.dt, None);
        state.data = new_data;
    }

    // Write final state back to graph
    write_state_to_graph(graph, &state);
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
        let flux = compute_flux(1.0, 0.0, 2.0, 0.5, 1.0);
        // (2.0 + 0.5) * (1.0 - 0.0) = 2.5
        assert!((flux - 2.5).abs() < 1e-10);

        let flux_eq = compute_flux(0.5, 0.5, 2.0, 0.5, 1.0);
        assert!((flux_eq - 0.0).abs() < 1e-10);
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
