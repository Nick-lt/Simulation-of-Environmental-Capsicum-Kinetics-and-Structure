use capsicum_fspm::graph::{
    NutrientState, PlantGraph, SimulationParams, TissueNode, TissueType, TransportEdge,
};
use capsicum_fspm::nutrients::advance_calcium_transport;
use capsicum_fspm::phenology::{advance_phenology, PhenologyThresholds};
use capsicum_fspm::stress::{update_stress_factors, StressThresholds};

fn baseline_nutrients() -> NutrientState {
    NutrientState {
        nitrogen: 5.0,
        phosphorus: 2.0,
        potassium: 3.0,
        calcium: 1.0,
        iron: 0.01,
        manganese: 0.005,
    }
}

#[test]
fn demo_calcium_stress_on_fruits() {
    let params = SimulationParams::default_canalization();
    let mut graph = PlantGraph::new(params);

    // Root with Ca=3.0 (soil source), others with baseline Ca=1.0
    let root = graph.add_node(
        TissueNode::new("root", TissueType::Root, [0.0, 0.0, -3.0])
            .with_nutrients(NutrientState {
                calcium: 3.0,
                ..baseline_nutrients()
            }),
    );
    let stem = graph.add_node(
        TissueNode::new("stem", TissueType::Internode, [0.0, 0.0, 0.0])
            .with_nutrients(baseline_nutrients()),
    );
    let leaf = graph.add_node(
        TissueNode::new("leaf", TissueType::LeafPrimordium, [1.2, 0.0, 1.0])
            .with_nutrients(baseline_nutrients())
            .with_leaf_area(1.0)
            .with_auxin(2.0),
    );
    let fruit = graph.add_node(
        TissueNode::new("fruit", TissueType::Fruit, [0.5, 0.0, 0.8])
            .with_nutrients(baseline_nutrients()),
    );

    graph.add_edge(stem, root, TransportEdge::new(3.0).with_diffusion(0.01));
    graph.add_edge(root, stem, TransportEdge::new(3.0).with_diffusion(0.01));
    graph.add_edge(leaf, stem, TransportEdge::new(1.56));
    graph.add_edge(stem, leaf, TransportEdge::new(1.56));
    graph.add_edge(stem, fruit, TransportEdge::new(0.94));
    graph.add_edge(fruit, stem, TransportEdge::new(0.94));

    let pheno = PhenologyThresholds::default();
    advance_phenology(&mut graph, 10.0, &pheno);

    // Ca transport: 500 steps × 0.02s = 10s of xylem flow
    for _ in 0..500 {
        advance_calcium_transport(&mut graph, 0.02, 3.0, 2.0, 0.06, 1.0);
    }

    update_stress_factors(&mut graph, &StressThresholds::default());

    let leaf_ca = graph.graph[leaf].nutrients.calcium;
    let fruit_ca = graph.graph[fruit].nutrients.calcium;
    let leaf_stress = graph.graph[leaf].nutrient_stress_factor;
    let fruit_stress = graph.graph[fruit].nutrient_stress_factor;

    eprintln!(
        "Low-Ca soil: leaf Ca={:.3} stress={:.3}  |  fruit Ca={:.3} stress={:.3}",
        leaf_ca, leaf_stress, fruit_ca, fruit_stress
    );

    assert!(
        leaf_ca > fruit_ca,
        "Leaf should receive more Ca than fruit through xylem (leaf={:.3}, fruit={:.3})",
        leaf_ca, fruit_ca
    );
    assert!(
        fruit_stress < leaf_stress,
        "Fruit stress_factor should be lower than leaf (more stressed): fruit={:.3}, leaf={:.3}",
        fruit_stress, leaf_stress
    );
    assert!(
        leaf_stress > 0.8,
        "Leaf should be well-nourished (N=5.0), stress_factor={:.3} > 0.8",
        leaf_stress
    );
}
