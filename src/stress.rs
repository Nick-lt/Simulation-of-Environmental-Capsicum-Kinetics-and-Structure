use crate::graph::{PlantGraph, TissueType};

/// Threshold configuration for nutrient stress computation
#[derive(Debug, Clone, Copy)]
pub struct StressThresholds {
    /// Below this threshold, stress_factor = 0 (maximum stress)
    pub deficiency: f64,
    /// Above this threshold, stress_factor = 1 (no stress)
    pub sufficiency: f64,
}

impl Default for StressThresholds {
    fn default() -> Self {
        Self {
            deficiency: 0.5,
            sufficiency: 2.0,
        }
    }
}

/// Compute stress factor from a single concentration value.
/// Returns 0..=1, where 1 = no stress, 0 = maximum stress.
fn linear_stress(conc: f64, thresholds: &StressThresholds) -> f64 {
    if conc >= thresholds.sufficiency {
        return 1.0;
    }
    if conc <= thresholds.deficiency {
        return 0.0;
    }
    (conc - thresholds.deficiency) / (thresholds.sufficiency - thresholds.deficiency)
}

/// Update nutrient_stress_factor for all nodes.
///
/// For fruits: stress is triggered by low calcium (blossom-end rot mechanism).
/// For other organs: stress is triggered by low nitrogen (proxy for general nutrition).
pub fn update_stress_factors(
    graph: &mut PlantGraph,
    thresholds: &StressThresholds,
) {
    for node in graph.graph.node_weights_mut() {
        let key_conc = match node.tissue_type {
            TissueType::Fruit => node.nutrients.calcium,
            _ => node.nutrients.nitrogen,
        };
        node.nutrient_stress_factor = linear_stress(key_conc, thresholds);
    }
}

/// Get effective degradation rate adjusted by stress factor.
///
/// Under stress, degradation accelerates: eff_degradation = base_rate * (2.0 - stress_factor)
pub fn effective_degradation(base_rate: f64, stress: f64) -> f64 {
    base_rate * (2.0 - stress)
}

/// Get effective production rate adjusted by stress factor.
///
/// Under stress, production drops: eff_production = base_rate * stress_factor
pub fn effective_production(base_rate: f64, stress: f64) -> f64 {
    base_rate * stress
}

/// Get effective extension length (for growth) adjusted by stress factor.
pub fn effective_growth(base_extension: f64, stress: f64) -> f64 {
    base_extension * (0.3 + 0.7 * stress)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::{NutrientState, PlantGraph, SimulationParams, TissueNode, TissueType};

    #[test]
    fn test_linear_stress() {
        let t = StressThresholds::default();
        assert!((linear_stress(0.0, &t) - 0.0).abs() < 1e-9);
        assert!((linear_stress(0.5, &t) - 0.0).abs() < 1e-9);
        assert!((linear_stress(1.25, &t) - 0.5).abs() < 1e-9);
        assert!((linear_stress(2.0, &t) - 1.0).abs() < 1e-9);
        assert!((linear_stress(5.0, &t) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn test_fruit_stressed_by_low_ca() {
        let mut graph = PlantGraph::new(SimulationParams::default_canalization());
        let fruit = graph.add_node(
            TissueNode::new("fruit", TissueType::Fruit, [0.0, 0.0, 0.0])
                .with_nutrients(NutrientState {
                    nitrogen: 5.0,
                    phosphorus: 5.0,
                    potassium: 5.0,
                    calcium: 0.2, // low Ca
                    iron: 0.0,
                    manganese: 0.0,
                }),
        );
        let leaf = graph.add_node(
            TissueNode::new("leaf", TissueType::LeafPrimordium, [1.0, 0.0, 0.0])
                .with_nutrients(NutrientState {
                    nitrogen: 5.0,
                    phosphorus: 5.0,
                    potassium: 5.0,
                    calcium: 0.2, // low Ca doesn't matter for leaf
                    iron: 0.0,
                    manganese: 0.0,
                }),
        );

        update_stress_factors(&mut graph, &StressThresholds::default());

        let fruit_stress = graph.graph[fruit].nutrient_stress_factor;
        let leaf_stress = graph.graph[leaf].nutrient_stress_factor;

        assert!(fruit_stress < 0.1, "Fruit should be stressed by low Ca");
        assert!(leaf_stress > 0.9, "Leaf should not be stressed (high N)");
    }
}
