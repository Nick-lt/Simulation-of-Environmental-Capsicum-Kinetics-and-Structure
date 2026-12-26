use crate::graph::{OrganStage, PlantGraph, TissueType};

/// Time thresholds (model time units) for organ stage transitions
#[derive(Debug, Clone, Copy)]
pub struct PhenologyThresholds {
    pub primordium_to_expanding: f64,
    pub expanding_to_mature: f64,
    pub mature_to_senescing: f64,
    pub senescing_to_senescent: f64,
}

impl Default for PhenologyThresholds {
    fn default() -> Self {
        Self {
            primordium_to_expanding: 5.0,
            expanding_to_mature: 15.0,
            mature_to_senescing: 60.0,
            senescing_to_senescent: 80.0,
        }
    }
}

/// Determine the phenological stage from organ age
pub fn stage_from_age(age: f64, thresholds: &PhenologyThresholds) -> OrganStage {
    if age < thresholds.primordium_to_expanding {
        OrganStage::Primordium
    } else if age < thresholds.expanding_to_mature {
        OrganStage::Expanding
    } else if age < thresholds.mature_to_senescing {
        OrganStage::Mature
    } else if age < thresholds.senescing_to_senescent {
        OrganStage::Senescing
    } else {
        OrganStage::Senescent
    }
}

/// Compute leaf/transpiring area from stage and auxin level
pub fn compute_leaf_area(stage: OrganStage, auxin: f64) -> f64 {
    let k = (auxin * 0.5).min(2.0);
    match stage {
        OrganStage::Primordium => (0.01 + 0.01 * k).max(0.01),
        OrganStage::Expanding => (0.1 + 0.3 * k).max(0.1),
        OrganStage::Mature => (0.8 + 0.2 * k).min(2.0),
        OrganStage::Senescing => 0.25,
        OrganStage::Senescent => 0.05,
    }
}

/// Advance phenology for all organs: increment age, update stages and leaf areas
pub fn advance_phenology(
    graph: &mut PlantGraph,
    dt: f64,
    thresholds: &PhenologyThresholds,
) {
    for node_idx in graph.graph.node_indices() {
        let node = &mut graph.graph[node_idx];

        node.age += dt;

        match node.tissue_type {
            TissueType::LeafPrimordium => {
                node.stage = stage_from_age(node.age, thresholds);
            }
            // A fruit ripens, it does not run through leaf senescence.
            TissueType::Fruit => {
                node.stage = match stage_from_age(node.age, thresholds) {
                    OrganStage::Senescing | OrganStage::Senescent => OrganStage::Mature,
                    s => s,
                };
            }
            TissueType::Meristem => {
                node.stage = OrganStage::Mature;
            }
            TissueType::Internode | TissueType::Root | TissueType::Vascular => {
                node.stage = OrganStage::Mature;
            }
        }

        if node.tissue_type == TissueType::LeafPrimordium {
            node.leaf_area = compute_leaf_area(node.stage, node.auxin);
        }
    }
}

/// Check if a fruit can be set at an internode: pepper flowers form in the forks of
/// the stem, one per fork (assumed here for *C. annuum*), and the node must be
/// supplied with auxin.
pub fn can_initiate_fruit(graph: &PlantGraph, internode: petgraph::graph::NodeIndex) -> bool {
    let node = &graph.graph[internode];
    if node.tissue_type != TissueType::Internode || node.auxin <= 0.01 {
        return false;
    }
    let neighbors = graph.active_neighbors(internode);
    let is_fork = neighbors.iter().any(|&j| graph.graph[j].branch_order > node.branch_order);
    let has_fruit = neighbors.iter().any(|&j| graph.graph[j].tissue_type == TissueType::Fruit);
    is_fork && !has_fruit
}

/// Initiate a Fruit organ at an internode position
pub fn initiate_fruit(
    graph: &mut PlantGraph,
    internode: petgraph::graph::NodeIndex,
    auxin_initial: f64,
) -> Option<petgraph::graph::NodeIndex> {
    let pos = graph.graph[internode].position;
    let fruit = graph.add_node(
        crate::graph::TissueNode::new(
            &format!("fruit_{}", graph.node_count()),
            TissueType::Fruit,
            [pos[0] + 0.15, pos[1], pos[2] - 0.1], // pendulous, below its node
        )
        .with_auxin(auxin_initial * 0.3)
        .with_degradation(0.25),
    );

    let dist = 0.2;
    use crate::graph::TransportEdge;
    graph.add_edge(
        internode,
        fruit,
        TransportEdge::new(dist).with_transporter(0.05),
    );
    graph.add_edge(
        fruit,
        internode,
        TransportEdge::new(dist).with_transporter(0.01),
    );

    Some(fruit)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_stage_from_age() {
        let t = PhenologyThresholds::default();
        assert_eq!(stage_from_age(0.0, &t), OrganStage::Primordium);
        assert_eq!(stage_from_age(4.9, &t), OrganStage::Primordium);
        assert_eq!(stage_from_age(5.0, &t), OrganStage::Expanding);
        assert_eq!(stage_from_age(14.9, &t), OrganStage::Expanding);
        assert_eq!(stage_from_age(15.0, &t), OrganStage::Mature);
        assert_eq!(stage_from_age(59.9, &t), OrganStage::Mature);
        assert_eq!(stage_from_age(60.0, &t), OrganStage::Senescing);
        assert_eq!(stage_from_age(79.9, &t), OrganStage::Senescing);
        assert_eq!(stage_from_age(80.0, &t), OrganStage::Senescent);
    }

    #[test]
    fn test_leaf_area_grows() {
        let a_prim = compute_leaf_area(OrganStage::Primordium, 2.0);
        let a_exp = compute_leaf_area(OrganStage::Expanding, 2.0);
        let a_mat = compute_leaf_area(OrganStage::Mature, 2.0);
        let a_sen = compute_leaf_area(OrganStage::Senescing, 2.0);

        assert!(a_exp > a_prim, "Expanding should be larger than primordium");
        assert!(a_mat > a_exp, "Mature should be larger than expanding");
        assert!(a_sen < a_mat, "Senescing should regress");
    }

    #[test]
    fn test_advance_phenology_changes_stage() {
        use crate::graph::{PlantGraph, SimulationParams, TissueNode, TissueType};

        let mut graph = PlantGraph::new(SimulationParams::default_canalization());
        let leaf = graph.add_node(
            TissueNode::new("lf", TissueType::LeafPrimordium, [0.0, 0.0, 0.0])
                .with_auxin(2.0),
        );

        assert_eq!(graph.graph[leaf].stage, OrganStage::Primordium);
        let t = PhenologyThresholds::default();
        advance_phenology(&mut graph, 6.0, &t);
        assert_eq!(graph.graph[leaf].stage, OrganStage::Expanding);
        assert!(graph.graph[leaf].leaf_area > 0.01);
    }
}
