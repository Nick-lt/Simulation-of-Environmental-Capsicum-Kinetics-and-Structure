use petgraph::graph::{DiGraph, EdgeIndex, NodeIndex};
use serde::{Deserialize, Serialize};

/// =============================================================================
/// TISSUE NUTRIENT STATE
/// =============================================================================
/// Macro-elements: nitrogen (N), phosphorus (P), potassium (K), calcium (Ca).
/// Micro-elements: iron (Fe), manganese (Mn).
///
/// These are *relative* tissue levels of the structural (auxin) model, scaled so
/// that 2.0 is sufficient and 0.5 is severely deficient for every element. The
/// cultivation model in `crop` works in real units (mg, g/kg) instead.

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct NutrientState {
    /// Nitrogen level (relative)
    pub nitrogen: f64,
    /// Phosphorus concentration
    pub phosphorus: f64,
    /// Potassium concentration
    pub potassium: f64,
    /// Calcium concentration (xylem-transported, key for fruit disorders)
    pub calcium: f64,
    /// Iron level (carried along, not used by the stress model)
    pub iron: f64,
    /// Manganese level (carried along, not used by the stress model)
    pub manganese: f64,
}

impl NutrientState {
    pub fn zeros() -> Self {
        Self {
            nitrogen: 0.0,
            phosphorus: 0.0,
            potassium: 0.0,
            calcium: 0.0,
            iron: 0.0,
            manganese: 0.0,
        }
    }

    pub fn balanced_npk(n: f64, p: f64, k: f64) -> Self {
        Self {
            nitrogen: n,
            phosphorus: p,
            potassium: k,
            calcium: 2.0,
            iron: 0.01,
            manganese: 0.005,
        }
    }
}

/// =============================================================================
/// TISSUE TYPES
/// =============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TissueType {
    /// Apical or lateral meristem - auxin source
    Meristem,
    /// Stem internode - transport tissue
    Internode,
    /// Leaf - auxin source while it develops, weak later
    LeafPrimordium,
    /// Root tissue - nutrient uptake, auxin sink
    Root,
    /// Vascular tissue - future specialized transport
    #[allow(dead_code)]
    Vascular,
    /// Fruit — auxin source (seeds) and strong carbon sink; low transpiration (Ca deficiency risk)
    Fruit,
}

/// Phenological stage of an organ
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OrganStage {
    /// Newly initiated bud / primordium
    Primordium,
    /// Active growth phase
    Expanding,
    /// Fully developed, functional
    Mature,
    /// Beginning of degradation
    Senescing,
    /// Degraded, non-functional
    Senescent,
}

impl std::fmt::Display for TissueType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TissueType::Meristem => write!(f, "Meristem"),
            TissueType::Internode => write!(f, "Internode"),
            TissueType::LeafPrimordium => write!(f, "LeafPrimordium"),
            TissueType::Root => write!(f, "Root"),
            TissueType::Vascular => write!(f, "Vascular"),
            TissueType::Fruit => write!(f, "Fruit"),
        }
    }
}

/// =============================================================================
/// TISSUE NODE (vertex in the plant graph)
/// =============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TissueNode {
    /// Unique identifier (petgraph assigns this)
    #[serde(skip)]
    pub id: usize,
    /// Human-readable label for debugging
    pub label: String,
    /// Auxin concentration C_i (arbitrary units, typically μM)
    pub auxin: f64,
    /// Local auxin production rate P_i (μM/s), >0 in meristems
    pub production_rate: f64,
    /// Auxin degradation/metabolism rate λ (1/s)
    pub degradation_rate: f64,
    /// Tissue classification
    pub tissue_type: TissueType,
    /// 3D spatial position [x, y, z] in mm (z = up/gravity axis)
    pub position: [f64; 3],
    /// Tissue nutrient levels
    pub nutrients: NutrientState,
    /// Nutrient status: 1 = no stress, 0 = maximum stress
    pub nutrient_stress_factor: f64,
    /// Organ age in model time units (0 at creation)
    pub age: f64,
    /// Current phenological stage
    pub stage: OrganStage,
    /// Effective leaf/transpiring surface area (mm²); 0 for non-leaf organs
    pub leaf_area: f64,
    /// Accumulated curvature (rad/mm) for gravitropism-proprioception model
    pub curvature: f64,
    /// Gravitropic set-point angle (radians from vertical). 0 = straight up, π/2 = horizontal
    pub gravitropic_set_point: f64,
    /// Branch order: 0 = main stem, 1 = first-order branch, 2 = second-order, etc.
    pub branch_order: usize,
    /// > 0 while the node is in the elongation zone. Only growing tips are; segments
    /// left behind them are mature and keep their curvature.
    pub elongation_zone_remaining: f64,
}

impl TissueNode {
    pub fn new(label: &str, tissue_type: TissueType, position: [f64; 3]) -> Self {
        let production_rate = match tissue_type {
            TissueType::Meristem => 1.0,
            TissueType::Fruit => 0.2,
            _ => 0.0,
        };
        let degradation_rate = match tissue_type {
            TissueType::Meristem => 0.05,
            TissueType::LeafPrimordium => 0.1,
            TissueType::Fruit => 0.15,
            _ => 0.02,
        };
        let stage = match tissue_type {
            TissueType::LeafPrimordium | TissueType::Fruit => OrganStage::Primordium,
            _ => OrganStage::Mature,
        };
        Self {
            id: 0,
            label: label.to_string(),
            auxin: 0.0,
            production_rate,
            degradation_rate,
            tissue_type,
            position,
            nutrients: NutrientState::zeros(),
            nutrient_stress_factor: 1.0,
            age: 0.0,
            stage,
            leaf_area: if tissue_type == TissueType::LeafPrimordium { 0.01 } else { 0.0 },
            curvature: 0.0,
            gravitropic_set_point: 0.0,
            branch_order: 0,
            elongation_zone_remaining: if tissue_type == TissueType::Meristem { 30.0 } else { 5.0 },
        }
    }

    pub fn with_auxin(mut self, auxin: f64) -> Self {
        self.auxin = auxin;
        self
    }

    pub fn with_production(mut self, rate: f64) -> Self {
        self.production_rate = rate;
        self
    }

    pub fn with_degradation(mut self, rate: f64) -> Self {
        self.degradation_rate = rate;
        self
    }

    pub fn with_nutrients(mut self, nutrients: NutrientState) -> Self {
        self.nutrients = nutrients;
        self
    }

    pub fn with_age(mut self, age: f64) -> Self {
        self.age = age;
        self
    }

    pub fn with_stage(mut self, stage: OrganStage) -> Self {
        self.stage = stage;
        self
    }

    pub fn with_leaf_area(mut self, area: f64) -> Self {
        self.leaf_area = area;
        self
    }

    pub fn with_gravitropic_set_point(mut self, angle_rad: f64) -> Self {
        self.gravitropic_set_point = angle_rad;
        self
    }

    pub fn with_branch_order(mut self, order: usize) -> Self {
        self.branch_order = order;
        self
    }

    pub fn with_elongation_zone(mut self, seconds: f64) -> Self {
        self.elongation_zone_remaining = seconds;
        self
    }
}

/// =============================================================================
/// TRANSPORT EDGE (directed edge in the plant graph)
/// =============================================================================

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct TransportEdge {
    /// Transporter strength T_ij - state variable, evolves dynamically
    pub transporter_strength: f64,
    /// Passive diffusion coefficient D (μm²/s scaled)
    pub diffusion_coefficient: f64,
    /// Physical length between nodes (mm), affects flux scaling
    pub length: f64,
    /// Maximum transporter strength; polarization saturates as T approaches it
    pub max_capacity: f64,
    /// False once growth has replaced this link by a new segment. Such edges stay in
    /// the graph (so that indices are stable) but carry nothing.
    #[serde(default = "default_active")]
    pub active: bool,
}

fn default_active() -> bool {
    true
}

impl TransportEdge {
    pub fn new(length: f64) -> Self {
        Self {
            transporter_strength: 0.1,
            diffusion_coefficient: 0.5,
            length,
            max_capacity: 10.0,
            active: true,
        }
    }

    /// Permanently disconnect this edge.
    pub fn deactivate(&mut self) {
        self.active = false;
        self.transporter_strength = 0.0;
        self.diffusion_coefficient = 0.0;
    }

    pub fn with_transporter(mut self, strength: f64) -> Self {
        self.transporter_strength = strength;
        self
    }

    pub fn with_diffusion(mut self, diffusion: f64) -> Self {
        self.diffusion_coefficient = diffusion;
        self
    }

    pub fn with_capacity(mut self, capacity: f64) -> Self {
        self.max_capacity = capacity;
        self
    }
}

/// =============================================================================
/// SIMULATION PARAMETERS
/// =============================================================================

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct SimulationParams {
    /// α: transporter polarization growth rate
    pub alpha: f64,
    /// β: transporter decay/degradation rate
    pub beta: f64,
    /// feedback_k: threshold in nonlinear feedback g(f)
    pub feedback_k: f64,
    /// Time step Δt (model time units)
    pub dt: f64,
    /// Total simulation time (model time units)
    pub total_time: f64,
    /// Export snapshot interval (number of steps)
    pub export_interval: usize,
    /// Random seed for stochastic initialization
    pub seed: Option<u64>,
}

impl SimulationParams {
    /// Default parameters tuned for canalization emergence on small graphs.
    /// Based on order-of-magnitude estimates from Arabidopsis literature.
    pub fn default_canalization() -> Self {
        Self {
            alpha: 2.0,
            beta: 0.5,
            feedback_k: 0.3,
            dt: 0.01,
            total_time: 100.0,
            export_interval: 10,
            seed: Some(42),
        }
    }

    pub fn with_alpha(mut self, alpha: f64) -> Self {
        self.alpha = alpha;
        self
    }

    pub fn with_beta(mut self, beta: f64) -> Self {
        self.beta = beta;
        self
    }

    pub fn with_feedback_k(mut self, k: f64) -> Self {
        self.feedback_k = k;
        self
    }

    pub fn with_dt(mut self, dt: f64) -> Self {
        self.dt = dt;
        self
    }

    pub fn with_total_time(mut self, t: f64) -> Self {
        self.total_time = t;
        self
    }
}

/// =============================================================================
/// PLANT GRAPH CONTAINER
/// =============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlantGraph {
    /// The directed graph: nodes = tissue segments, edges = transport connections
    pub graph: DiGraph<TissueNode, TransportEdge>,
    /// Simulation parameters
    pub params: SimulationParams,
}

impl PlantGraph {
    pub fn new(params: SimulationParams) -> Self {
        Self {
            graph: DiGraph::new(),
            params,
        }
    }

    pub fn add_node(&mut self, node: TissueNode) -> NodeIndex {
        let idx = self.graph.add_node(node);
        self.graph[idx].id = idx.index();
        idx
    }

    pub fn add_edge(&mut self, from: NodeIndex, to: NodeIndex, edge: TransportEdge) -> EdgeIndex {
        self.graph.add_edge(from, to, edge)
    }

    pub fn node_count(&self) -> usize {
        self.graph.node_count()
    }

    pub fn edge_count(&self) -> usize {
        self.graph.edge_count()
    }

    /// Initialize all nodes with balanced NPK nutrients
    pub fn initialize_nutrients_balanced(&mut self, n: f64, p: f64, k: f64) {
        for node in self.graph.node_weights_mut() {
            node.nutrients = NutrientState::balanced_npk(n, p, k);
        }
    }

    /// Apply small random perturbation to auxin concentrations (stochastic init)
    pub fn perturb_auxin(&mut self, magnitude: f64, seed: u64) {
        use rand::{rngs::StdRng, Rng, SeedableRng};
        let mut rng = StdRng::seed_from_u64(seed);
        for node in self.graph.node_weights_mut() {
            let noise: f64 = rng.gen_range(-magnitude..magnitude);
            node.auxin = (node.auxin + noise).max(0.0);
        }
    }

    /// Get total auxin in system (conservation check)
    pub fn total_auxin(&self) -> f64 {
        self.graph.node_weights().map(|n| n.auxin).sum()
    }

    /// Get max transporter strength (for canalization detection)
    pub fn max_transporter_strength(&self) -> f64 {
        self.graph
            .edge_weights()
            .map(|e| e.transporter_strength)
            .fold(0.0, f64::max)
    }

    /// Get edges sorted by transporter strength descending
    pub fn sorted_edges_by_strength(&self) -> Vec<(EdgeIndex, f64, usize, usize)> {
        let mut edges: Vec<_> = self
            .graph
            .edge_indices()
            .map(|e| {
                let (s, t) = self.graph.edge_endpoints(e).unwrap();
                (e, self.graph[e].transporter_strength, s.index(), t.index())
            })
            .collect();
        edges.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        edges
    }

    /// Neighbours joined to `node` by at least one active edge, without duplicates.
    pub fn active_neighbors(&self, node: NodeIndex) -> Vec<NodeIndex> {
        use petgraph::visit::EdgeRef;
        use petgraph::Direction::{Incoming, Outgoing};
        let mut out: Vec<NodeIndex> = self
            .graph
            .edges_directed(node, Outgoing)
            .filter(|e| e.weight().active)
            .map(|e| e.target())
            .chain(
                self.graph
                    .edges_directed(node, Incoming)
                    .filter(|e| e.weight().active)
                    .map(|e| e.source()),
            )
            .collect();
        out.sort();
        out.dedup();
        out
    }

    /// Canalization index of the current transporter strengths,
    /// see [`crate::simulation::canalization_index`].
    pub fn canalization_index(&self) -> f64 {
        let strengths: Vec<f64> = self.graph.edge_weights().map(|e| e.transporter_strength).collect();
        crate::simulation::canalization_index(&strengths)
    }
}
