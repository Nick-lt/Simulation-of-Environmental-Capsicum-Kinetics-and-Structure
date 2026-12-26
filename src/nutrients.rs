//! Nutrient supply of the structural (auxin) model.
//!
//! Everything here is in *relative* units (tissue level 2.0 = sufficient, soil level
//! ~2-5 = fertile). For real units, water chemistry and fertilizers see `crop`.

use crate::graph::{NutrientState, OrganStage, PlantGraph, TissueType};
use petgraph::graph::NodeIndex;

/// Soil nutrient levels available to the root (relative units)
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

/// Michaelis-Menten uptake parameters for root absorption.
///
/// `vmax_n/p/k` are influx rates per organ. Uptake is balanced by efflux and
/// growth dilution (`turnover`), so tissue settles at
/// `vmax/turnover · S/(Km + S)`: it follows the soil level and saturates.
/// `vmax_ca` is the largest Ca level the xylem sap can reach.
#[derive(Debug, Clone, Copy)]
pub struct UptakeParams {
    pub vmax_n: f64,
    pub km_n: f64,
    pub vmax_p: f64,
    pub km_p: f64,
    pub vmax_k: f64,
    pub km_k: f64,
    pub turnover: f64,
    pub vmax_ca: f64,
    pub km_ca: f64,
}

impl Default for UptakeParams {
    fn default() -> Self {
        Self {
            vmax_n: 4.0,
            km_n: 1.0,
            vmax_p: 3.0,
            km_p: 0.5,
            vmax_k: 4.0,
            km_k: 0.8,
            turnover: 1.0,
            vmax_ca: 4.0,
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
            root: NutrientState {
                nitrogen: 0.005,
                phosphorus: 0.002,
                potassium: 0.003,
                ..NutrientState::zeros()
            },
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

/// Organs connected to a root, in breadth-first order from it, with their parents.
/// Direction in space plays no role: a hanging fruit is still downstream of its node.
fn xylem_tree(graph: &PlantGraph) -> Option<(Vec<NodeIndex>, Vec<Option<NodeIndex>>)> {
    let root = graph
        .graph
        .node_indices()
        .find(|&i| graph.graph[i].tissue_type == TissueType::Root)?;
    let mut parents = vec![None; graph.node_count()];
    let mut order = vec![root];
    parents[root.index()] = Some(root);
    let mut next = 0;
    while next < order.len() {
        let current = order[next];
        next += 1;
        for j in graph.active_neighbors(current) {
            if parents[j.index()].is_none() {
                parents[j.index()] = Some(current);
                order.push(j);
            }
        }
    }
    Some((order, parents))
}

/// Advance N/P/K by `dt`: root uptake delivered through the xylem to every organ
/// connected to a root, redistribution between neighbours (phloem, treated as
/// diffusion) and consumption. Without a root there is no uptake.
pub fn advance_nutrient_transport(
    graph: &mut PlantGraph,
    dt: f64,
    soil: &SoilConcentration,
    uptake: &UptakeParams,
    consumption: &ConsumptionRates,
) {
    let n_nodes = graph.node_count();
    if n_nodes == 0 || dt <= 0.0 {
        return;
    }
    let mut supplied = vec![false; n_nodes];
    if let Some((order, _)) = xylem_tree(graph) {
        for i in order {
            supplied[i.index()] = true;
        }
    }

    // Conductance of every link and the explicit-Euler stability limit it implies
    let mut total_g = vec![0.0; n_nodes];
    let links: Vec<(usize, usize, f64)> = graph
        .graph
        .edge_indices()
        .filter(|&e| graph.graph[e].active)
        .map(|e| {
            let (a, b) = graph.graph.edge_endpoints(e).unwrap();
            let edge = &graph.graph[e];
            let g = edge.diffusion_coefficient / edge.length.max(0.1);
            total_g[a.index()] += g;
            total_g[b.index()] += g;
            (a.index(), b.index(), g)
        })
        .collect();
    let fastest = total_g.iter().fold(uptake.turnover, |m, &g| f64::max(m, g));
    let n_sub = (fastest * dt / 0.25).ceil().max(1.0) as usize;
    let h = dt / n_sub as f64;

    let influx = [
        mm_uptake(uptake.vmax_n, uptake.km_n, soil.nitrogen),
        mm_uptake(uptake.vmax_p, uptake.km_p, soil.phosphorus),
        mm_uptake(uptake.vmax_k, uptake.km_k, soil.potassium),
    ];
    let mut conc: Vec<[f64; 3]> = graph
        .graph
        .node_weights()
        .map(|n| [n.nutrients.nitrogen, n.nutrients.phosphorus, n.nutrients.potassium])
        .collect();
    let used: Vec<[f64; 3]> = graph
        .graph
        .node_weights()
        .map(|n| {
            let c = consumption_for(consumption, n.tissue_type);
            [c.nitrogen, c.phosphorus, c.potassium]
        })
        .collect();

    for _ in 0..n_sub {
        let mut delta = vec![[0.0; 3]; n_nodes];
        for &(a, b, g) in &links {
            for k in 0..3 {
                let flow = g * (conc[a][k] - conc[b][k]);
                delta[a][k] -= flow;
                delta[b][k] += flow;
            }
        }
        for i in 0..n_nodes {
            for k in 0..3 {
                if supplied[i] {
                    delta[i][k] += influx[k] - uptake.turnover * conc[i][k];
                }
                conc[i][k] = (conc[i][k] + h * (delta[i][k] - used[i][k])).max(0.0);
            }
        }
    }

    for (node, c) in graph.graph.node_weights_mut().zip(&conc) {
        node.nutrients.nitrogen = c[0];
        node.nutrients.phosphorus = c[1];
        node.nutrients.potassium = c[2];
    }
}

/// -------------------------------------------------------------------------
/// CALCIUM XYLEM TRANSPORT (directional, transpiration-driven)
/// -------------------------------------------------------------------------

/// Rate at which stem segments pass xylem sap on; fast compared to growth.
const XYLEM_RATE: f64 = 10.0;
/// Water import of a fruit (growth water plus little transpiration) relative to a
/// unit of leaf area.
const FRUIT_PULL: f64 = 0.3;
/// Dilution of fruit Ca while the fruit is still expanding.
const FRUIT_DILUTION: f64 = 0.15;

/// Unlike N/P/K, Ca is practically immobile in the phloem. It enters with the
/// transpiration stream and is split at every node in proportion to the water drawn
/// by the organs above it. Fruits transpire little, so they receive little Ca: the
/// mechanistic basis of blossom-end rot.
pub fn advance_calcium_transport(
    graph: &mut PlantGraph,
    dt: f64,
    soil_calcium: f64,
    km_ca: f64,
    vmax_ca: f64,
    transpiration_rate: f64, // per-unit-area pull constant
) {
    let Some((order, parents)) = xylem_tree(graph) else {
        return;
    };

    // Water drawn through every node: its own plus everything downstream of it
    let mut pull: Vec<f64> = graph
        .graph
        .node_weights()
        .map(|n| match n.tissue_type {
            TissueType::LeafPrimordium => n.leaf_area * transpiration_rate,
            TissueType::Fruit => FRUIT_PULL * transpiration_rate,
            _ => 0.0,
        })
        .collect();
    for &i in order.iter().skip(1).rev() {
        pull[parents[i.index()].unwrap().index()] += pull[i.index()];
    }

    let mut ca: Vec<f64> = graph.graph.node_weights().map(|n| n.nutrients.calcium).collect();
    let root = order[0].index();
    ca[root] += dt * pull[root] * mm_uptake(vmax_ca, km_ca, soil_calcium);

    // Pass sap on, parents before children
    let mut children: Vec<Vec<usize>> = vec![vec![]; graph.node_count()];
    for &i in order.iter().skip(1) {
        children[parents[i.index()].unwrap().index()].push(i.index());
    }
    let passed = 1.0 - (-XYLEM_RATE * dt).exp();
    for &i in &order {
        let i = i.index();
        let downstream: f64 = children[i].iter().map(|&c| pull[c]).sum();
        if downstream <= 0.0 {
            continue;
        }
        let out = ca[i] * passed;
        ca[i] -= out;
        for &c in &children[i] {
            ca[c] += out * pull[c] / downstream;
        }
    }

    for (node, c) in graph.graph.node_weights_mut().zip(ca) {
        let growing = matches!(node.stage, OrganStage::Primordium | OrganStage::Expanding);
        let dilution = if node.tissue_type == TissueType::Fruit && growing { (-FRUIT_DILUTION * dt).exp() } else { 1.0 };
        node.nutrients.calcium = c * dilution;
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
    fn test_tissue_follows_soil_level() {
        let leaf_n = |soil_n: f64| {
            let mut graph = make_root_to_leaf();
            let soil = SoilConcentration { nitrogen: soil_n, ..SoilConcentration::default() };
            for _ in 0..100 {
                advance_nutrient_transport(&mut graph, 0.5, &soil, &UptakeParams::default(), &ConsumptionRates::default());
            }
            graph.graph.node_weights().find(|n| n.tissue_type == TissueType::LeafPrimordium).unwrap().nutrients.nitrogen
        };
        assert!(leaf_n(0.1) < 0.5, "poor soil must cause deficiency");
        assert!(leaf_n(5.0) > 2.0, "fertile soil must be sufficient");
        assert!(leaf_n(500.0) < 5.0, "uptake must saturate");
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
        // than fruit, which draws little water
        assert!(
            leaf_ca > fruit_ca,
            "Leaf should receive more Ca than fruit: leaf={leaf_ca:.3}, fruit={fruit_ca:.3}"
        );
    }
}
