use crate::graph::{NutrientState, PlantGraph, TissueType};

/// External soil nutrient concentrations (user/experiment parameter)
#[derive(Debug, Clone, Copy)]
pub struct SoilConcentration {
    pub nitrogen: f64,
    pub phosphorus: f64,
    pub potassium: f64,
    pub calcium: f64,
}

impl Default for SoilConcentration {
    fn default() -> Self {
        Self {
            nitrogen: 5.0,
            phosphorus: 2.0,
            potassium: 3.0,
            calcium: 2.0,
        }
    }
}

/// Michaelis-Menten uptake parameters for root absorption
#[derive(Debug, Clone, Copy)]
pub struct UptakeParams {
    pub vmax_n: f64,
    pub km_n: f64,
    pub vmax_p: f64,
    pub km_p: f64,
    pub vmax_k: f64,
    pub km_k: f64,
    /// Calcium xylem transport params
    pub vmax_ca: f64,
    pub km_ca: f64,
}

impl Default for UptakeParams {
    fn default() -> Self {
        Self {
            vmax_n: 0.05,
            km_n: 1.0,
            vmax_p: 0.03,
            km_p: 0.5,
            vmax_k: 0.04,
            km_k: 0.8,
            vmax_ca: 0.06,
            km_ca: 2.0,
        }
    }
}

/// Consumption rates per tissue type (per second)
#[derive(Debug, Clone, Copy)]
pub struct ConsumptionRates {
    pub meristem: NutrientState,
    pub leaf: NutrientState,
    pub internode: NutrientState,
    pub fruit: NutrientState,
    pub root: NutrientState,
}

impl Default for ConsumptionRates {
    fn default() -> Self {
        Self {
            meristem: NutrientState {
                nitrogen: 0.01,
                phosphorus: 0.005,
                potassium: 0.008,
                calcium: 0.0,
                iron: 0.0,
                manganese: 0.0,
            },
            leaf: NutrientState {
                nitrogen: 0.02,
                phosphorus: 0.01,
                potassium: 0.015,
                calcium: 0.0,
                iron: 0.0,
                manganese: 0.0,
            },
            internode: NutrientState {
                nitrogen: 0.005,
                phosphorus: 0.002,
                potassium: 0.003,
                calcium: 0.0,
                iron: 0.0,
                manganese: 0.0,
            },
            fruit: NutrientState {
                nitrogen: 0.03,
                phosphorus: 0.02,
                potassium: 0.03,
                calcium: 0.0,
                iron: 0.0,
                manganese: 0.0,
            },
            root: NutrientState::zeros(),
        }
    }
}

/// Michaelis-Menten uptake rate
fn mm_uptake(vmax: f64, km: f64, conc: f64) -> f64 {
    if conc <= 0.0 || vmax <= 0.0 {
        return 0.0;
    }
    vmax * conc / (km + conc)
}

/// Get the consumption rate for a given tissue type
fn consumption_for(consumption: &ConsumptionRates, tissue: TissueType) -> NutrientState {
    match tissue {
        TissueType::Meristem => consumption.meristem,
        TissueType::LeafPrimordium => consumption.leaf,
        TissueType::Internode => consumption.internode,
        TissueType::Fruit => consumption.fruit,
        TissueType::Root => consumption.root,
        TissueType::Vascular => consumption.internode,
    }
}

/// Run one explicit Euler step of passive diffusive N/P/K transport.
///
/// Unlike auxin, there is no PIN-mediate feedback or transporter dynamics.
/// Nutients diffuse through existing edges and are consumed/uptaken locally.
pub fn advance_nutrient_transport(
    graph: &mut PlantGraph,
    dt: f64,
    soil: &SoilConcentration,
    uptake: &UptakeParams,
    consumption: &ConsumptionRates,
) {
    let n_nodes = graph.node_count();

    // Extract current concentrations into flat arrays
    let mut n_conc: Vec<f64> = (0..n_nodes)
        .map(|i| graph.graph[petgraph::graph::NodeIndex::new(i)].nutrients.nitrogen)
        .collect();
    let mut p_conc: Vec<f64> = (0..n_nodes)
        .map(|i| graph.graph[petgraph::graph::NodeIndex::new(i)].nutrients.phosphorus)
        .collect();
    let mut k_conc: Vec<f64> = (0..n_nodes)
        .map(|i| graph.graph[petgraph::graph::NodeIndex::new(i)].nutrients.potassium)
        .collect();

    // Diffusive flux along all edges — compute all fluxes first, then apply
    let mut flux_n: Vec<(usize, usize, f64)> = Vec::new();
    let mut flux_p: Vec<(usize, usize, f64)> = Vec::new();
    let mut flux_k: Vec<(usize, usize, f64)> = Vec::new();

    for edge in graph.graph.edge_indices() {
        let (src, tgt) = graph.graph.edge_endpoints(edge).unwrap();
        let diffusion = graph.graph[edge].diffusion_coefficient;
        let si = src.index();
        let ti = tgt.index();

        flux_n.push((si, ti, diffusion * (n_conc[si] - n_conc[ti]) * dt));
        flux_p.push((si, ti, diffusion * (p_conc[si] - p_conc[ti]) * dt));
        flux_k.push((si, ti, diffusion * (k_conc[si] - k_conc[ti]) * dt));
    }

    for (si, ti, f) in &flux_n {
        n_conc[*si] -= f;
        n_conc[*ti] += f;
    }
    for (si, ti, f) in &flux_p {
        p_conc[*si] -= f;
        p_conc[*ti] += f;
    }
    for (si, ti, f) in &flux_k {
        k_conc[*si] -= f;
        k_conc[*ti] += f;
    }

    // Root uptake (Michaelis-Menten) and tissue consumption
    for i in 0..n_nodes {
        let idx = petgraph::graph::NodeIndex::new(i);
        let node = &mut graph.graph[idx];

        // Uptake at roots from soil
        if node.tissue_type == TissueType::Root {
            n_conc[i] += dt * mm_uptake(uptake.vmax_n, uptake.km_n, soil.nitrogen);
            p_conc[i] += dt * mm_uptake(uptake.vmax_p, uptake.km_p, soil.phosphorus);
            k_conc[i] += dt * mm_uptake(uptake.vmax_k, uptake.km_k, soil.potassium);
        }

        // Consumption
        let c = consumption_for(consumption, node.tissue_type);
        n_conc[i] = (n_conc[i] - c.nitrogen * dt).max(0.0);
        p_conc[i] = (p_conc[i] - c.phosphorus * dt).max(0.0);
        k_conc[i] = (k_conc[i] - c.potassium * dt).max(0.0);

        // Write back
        node.nutrients.nitrogen = n_conc[i];
        node.nutrients.phosphorus = p_conc[i];
        node.nutrients.potassium = k_conc[i];
    }
}

/// -------------------------------------------------------------------------
/// CALCIUM XYLEM TRANSPORT (directional, transpiration-driven)
/// -------------------------------------------------------------------------
///
/// Unlike N/P/K which diffuse bidirectionally, Ca is transported only upward
/// through the xylem, driven by transpiration pull from leaves. Fruits with
/// low transpiration (small leaf_area) receive less Ca — the mechanistic
/// basis for blossom-end rot.
pub fn advance_calcium_transport(
    graph: &mut PlantGraph,
    dt: f64,
    soil_calcium: f64,         // μg / g DW equivalent
    km_ca: f64,
    vmax_ca: f64,
    transpiration_rate: f64,   // per-unit-area pull constant
) {
    let n_nodes = graph.node_count();
    if n_nodes == 0 {
        return;
    }

    // Step 1 — find root (lowest z position)
    let mut root_idx: Option<petgraph::graph::NodeIndex> = None;
    let mut lowest_z = f64::MAX;
    for i in graph.graph.node_indices() {
        let z = graph.graph[i].position[2];
        if z < lowest_z {
            lowest_z = z;
            root_idx = Some(i);
        }
    }
    let root = match root_idx {
        Some(r) => r,
        None => return,
    };

    // Step 2 — BFS from root, building parent relationships and node order
    let mut parents: Vec<Option<usize>> = vec![None; n_nodes];
    let mut order: Vec<usize> = Vec::with_capacity(n_nodes);
    let mut queue: Vec<usize> = vec![root.index()];
    parents[root.index()] = Some(root.index());

    while let Some(current) = queue.pop() {
        order.push(current);
        // Find neighbors: nodes connected to `current` with higher z
        for edge in graph.graph.edge_indices() {
            let (src, tgt) = graph.graph.edge_endpoints(edge).unwrap();
            let candidate = if src.index() == current { tgt } else if tgt.index() == current { src } else { continue };
            let ci = candidate.index();
            if parents[ci].is_some() {
                continue; // already visited
            }
            // Only go upward (higher or equal z)
            if graph.graph[candidate].position[2] >= graph.graph[petgraph::graph::NodeIndex::new(current)].position[2] {
                parents[ci] = Some(current);
                queue.push(ci);
            }
        }
    }

    // Step 3 — compute downstream transpiration pull for every node
    let mut pull: Vec<f64> = vec![0.0; n_nodes];
    for i in 0..n_nodes {
        let node = &graph.graph[petgraph::graph::NodeIndex::new(i)];
        if node.tissue_type == TissueType::LeafPrimordium {
            pull[i] = node.leaf_area * transpiration_rate;
        } else if node.tissue_type == TissueType::Fruit {
            pull[i] = 0.02 * transpiration_rate; // fruits transpire very little
        }
    }

    // Accumulate pull upward (from leaves toward root, reverse BFS order)
    for &i in order.iter().rev() {
        if let Some(p) = parents[i] {
            if p != i {
                pull[p] += pull[i];
            }
        }
    }

    // Step 4 — root uptake
    let ri = root.index();
    let mut ca_conc: Vec<f64> = (0..n_nodes)
        .map(|i| graph.graph[petgraph::graph::NodeIndex::new(i)].nutrients.calcium)
        .collect();
    ca_conc[ri] += dt * mm_uptake(vmax_ca, km_ca, soil_calcium);

    // Step 5 — transport Ca downstream (root→branches) in BFS order
    for &i in &order {
        let parent_pull = pull[i].max(0.001);
        let parent_ca = ca_conc[i];

        // First pass: compute all child flows (avoid order-dependent error)
        let mut flows: Vec<(usize, f64)> = Vec::new();
        for edge in graph.graph.edge_indices() {
            let (src, tgt) = graph.graph.edge_endpoints(edge).unwrap();
            let child = if src.index() == i { tgt } else { continue };
            let ci = child.index();
            if parents[ci] != Some(i) {
                continue;
            }
            let child_pull = pull[ci];
            let fraction = (child_pull / parent_pull).min(1.0);
            let ca_flow = fraction * parent_ca * dt;
            flows.push((ci, ca_flow));
        }

        // Second pass: apply flows
        for (ci, ca_flow) in flows {
            ca_conc[i] = (ca_conc[i] - ca_flow).max(0.0);
            ca_conc[ci] += ca_flow;
        }
    }

    // Write back
    for i in 0..n_nodes {
        graph.graph[petgraph::graph::NodeIndex::new(i)].nutrients.calcium = ca_conc[i].max(0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::{SimulationParams, TissueNode, TransportEdge};

    fn make_root_to_leaf() -> PlantGraph {
        let mut graph = PlantGraph::new(SimulationParams::default_canalization());
        let root = graph.add_node(TissueNode::new("root", TissueType::Root, [0.0, 0.0, -2.0]));
        let stem = graph.add_node(TissueNode::new("stem", TissueType::Internode, [0.0, 0.0, 0.0]));
        let leaf = graph.add_node(TissueNode::new("leaf", TissueType::LeafPrimordium, [0.0, 0.0, 1.0]));

        graph.add_edge(stem, root, TransportEdge::new(2.0).with_diffusion(0.01));
        graph.add_edge(root, stem, TransportEdge::new(2.0).with_diffusion(0.01));
        graph.add_edge(leaf, stem, TransportEdge::new(1.0).with_diffusion(0.01));
        graph.add_edge(stem, leaf, TransportEdge::new(1.0).with_diffusion(0.01));

        graph
    }

    #[test]
    fn test_root_uptake_increases_n() {
        let mut graph = make_root_to_leaf();
        let soil = SoilConcentration::default();
        let uptake = UptakeParams::default();
        let consumption = ConsumptionRates::default();

        // Initialize root with some N so diffusion doesn't drain it immediately
        for node in graph.graph.node_weights_mut() {
            if node.tissue_type == TissueType::Root {
                node.nutrients.nitrogen = 2.0;
            }
        }

        for _ in 0..200 {
            advance_nutrient_transport(&mut graph, 0.1, &soil, &uptake, &consumption);
        }

        let root_n = graph.graph.node_weights()
            .find(|n| n.tissue_type == TissueType::Root)
            .unwrap().nutrients.nitrogen;
        assert!(root_n > 1.5, "Root should maintain/accumulate nitrogen, got {root_n}");
    }

    #[test]
    fn test_diffusion_redistributes() {
        let mut graph = PlantGraph::new(SimulationParams::default_canalization());
        let n0 = graph.add_node(TissueNode::new("a", TissueType::Internode, [0.0, 0.0, 0.0])
            .with_nutrients(NutrientState { nitrogen: 5.0, phosphorus: 0.0, potassium: 0.0, calcium: 0.0, iron: 0.0, manganese: 0.0 }));
        let n1 = graph.add_node(TissueNode::new("b", TissueType::Internode, [0.1, 0.0, 0.0])
            .with_nutrients(NutrientState::zeros()));

        graph.add_edge(n0, n1, TransportEdge::new(1.0));
        graph.add_edge(n1, n0, TransportEdge::new(1.0));

        let soil = SoilConcentration::default();
        let uptake = UptakeParams::default();
        let consumption = ConsumptionRates::default();

        for _ in 0..200 {
            advance_nutrient_transport(&mut graph, 0.05, &soil, &uptake, &consumption);
        }

        let n_0 = graph.graph[n0].nutrients.nitrogen;
        let n_1 = graph.graph[n1].nutrients.nitrogen;
        assert!((n_0 - n_1).abs() < 1.5, "Diffusion should equalize, got {n_0} vs {n_1}");
    }

    #[test]
    fn test_calcium_goes_to_leaves_not_fruits() {
        let mut graph = PlantGraph::new(SimulationParams::default_canalization());

        let root = graph.add_node(TissueNode::new("root", TissueType::Root, [0.0, 0.0, -3.0])
            .with_nutrients(NutrientState { nitrogen: 0.0, phosphorus: 0.0, potassium: 0.0, calcium: 2.0, iron: 0.0, manganese: 0.0 }));
        let stem = graph.add_node(TissueNode::new("stem", TissueType::Internode, [0.0, 0.0, 0.0]));
        let leaf = graph.add_node(TissueNode::new("leaf", TissueType::LeafPrimordium, [1.0, 0.0, 1.0])
            .with_leaf_area(1.0));
        let fruit = graph.add_node(TissueNode::new("fruit", TissueType::Fruit, [-0.5, 0.0, 1.0]));

        graph.add_edge(leaf, stem, TransportEdge::new(1.41));
        graph.add_edge(stem, leaf, TransportEdge::new(1.41));
        graph.add_edge(stem, fruit, TransportEdge::new(1.11));
        graph.add_edge(fruit, stem, TransportEdge::new(1.11));
        graph.add_edge(stem, root, TransportEdge::new(3.0));
        graph.add_edge(root, stem, TransportEdge::new(3.0));

        for _ in 0..100 {
            advance_calcium_transport(&mut graph, 0.1, 5.0, 2.0, 0.06, 1.0);
        }

        let leaf_ca = graph.graph[leaf].nutrients.calcium;
        let fruit_ca = graph.graph[fruit].nutrients.calcium;

        // Leaf with high transpiration (leaf_area=1) should get more Ca
        // than fruit with near-zero pull (0.02 * transpiration_rate)
        assert!(
            leaf_ca > fruit_ca,
            "Leaf should receive more Ca than fruit: leaf={leaf_ca:.3}, fruit={fruit_ca:.3}"
        );
    }
}
