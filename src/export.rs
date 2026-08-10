use crate::graph::{PlantGraph, SimulationParams};
use crate::simulation::SimulationResult;
use csv::Writer;
use std::fs::File;
use std::io;
use std::path::Path;

/// =============================================================================
/// METRICS CSV EXPORT
/// =============================================================================

/// Export lightweight metrics per time step for quick plotting
/// CSV columns: step, canalization_index, total_auxin, max_transporter_strength
pub fn export_metrics_csv(
    result: &SimulationResult,
    path: &Path,
) -> io::Result<()> {
    let file = File::create(path)?;
    let mut wtr = Writer::from_writer(file);

    wtr.write_record([
        "step",
        "canalization_index",
        "total_auxin",
        "max_transporter_strength",
    ])?;

    for (step_idx, _time) in result.times.iter().enumerate() {
        let state = &result.states[step_idx];
        let n_nodes = result.n_nodes(step_idx);
        let n_edges = result.n_edges(step_idx);

        let total_auxin: f64 = state[0..n_nodes].iter().sum();

        let max_transporter_strength = state[n_nodes..n_nodes + n_edges]
            .iter()
            .fold(0.0f64, |a, &b| a.max(b));

        let mut edge_strengths: Vec<f64> = state[n_nodes..n_nodes + n_edges].to_vec();
        edge_strengths.sort_by(|a, b| b.partial_cmp(a).unwrap_or(std::cmp::Ordering::Equal));

        let canalization_index = if edge_strengths.len() >= 2 {
            let max_t = edge_strengths[0];
            let second_t = edge_strengths[1];
            if max_t < 1e-9 {
                0.0
            } else {
                (max_t - second_t) / max_t
            }
        } else {
            0.0
        };

        wtr.write_record(&[
            step_idx.to_string(),
            format!("{:.6}", canalization_index),
            format!("{:.6}", total_auxin),
            format!("{:.6}", max_transporter_strength),
        ])?;
    }

    wtr.flush()?;
    Ok(())
}

/// Export full PlantGraph as JSON for visualization
pub fn export_graph_json(graph: &PlantGraph, path: &Path) -> io::Result<()> {
    let file = File::create(path)?;
    serde_json::to_writer_pretty(file, graph)?;
    Ok(())
}

/// =============================================================================
/// CSV EXPORT FORMATS
/// =============================================================================

/// Export simulation results to a single CSV file with full history.
/// 
/// Columns: time_step, time, variable_type, id, value
/// - variable_type: "node_auxin" or "edge_transporter"
/// - id: node label or edge "src->tgt"
/// 
/// This format is easy to load in Python/R/Julia for analysis.
/// For growth simulations, state dimensions vary per step — handled automatically.
pub fn export_full_history(
    result: &SimulationResult,
    graph: &PlantGraph,
    path: &Path,
) -> io::Result<()> {
    let file = File::create(path)?;
    let mut wtr = Writer::from_writer(file);

    // Write header
    wtr.write_record(["time_step", "time", "variable_type", "id", "value"])?;

    for (step, time) in result.times.iter().enumerate() {
        let n_nodes_step = result.n_nodes(step);
        let n_edges_step = result.n_edges(step);

        // Node auxin concentrations — only nodes that existed at this step
        for node_idx in 0..n_nodes_step {
            let node = &graph.graph[petgraph::graph::NodeIndex::new(node_idx)];
            wtr.write_record(&[
                step.to_string(),
                time.to_string(),
                "node_auxin".to_string(),
                node.label.clone(),
                result.node_concentration(step, node_idx).to_string(),
            ])?;
        }

        // Edge transporter strengths — only edges that existed at this step
        let edge_slice = result.edge_transporters(step);
        for edge_rel_idx in 0..n_edges_step {
            let edge_idx = result.idx_to_edge[edge_rel_idx];
            let (src, tgt) = graph.graph.edge_endpoints(edge_idx).unwrap();
            let src_label = &graph.graph[src].label;
            let tgt_label = &graph.graph[tgt].label;
            let edge_id = format!("{}->{}", src_label, tgt_label);
            wtr.write_record(&[
                step.to_string(),
                time.to_string(),
                "edge_transporter".to_string(),
                edge_id,
                edge_slice[edge_rel_idx].to_string(),
            ])?;
        }
    }

    wtr.flush()?;
    Ok(())
}

/// Export only the final state to CSV.
/// Useful for quick inspection after parameter sweep.
pub fn export_final_state(
    result: &SimulationResult,
    graph: &PlantGraph,
    path: &Path,
) -> io::Result<()> {
    let file = File::create(path)?;
    let mut wtr = Writer::from_writer(file);

    wtr.write_record(&[
        "category".to_string(),
        "id".to_string(),
        "value".to_string(),
    ])?;

    let last_step = result.states.len() - 1;
    let n_nodes_last = result.n_nodes(last_step);

    // Node auxin
    for node_idx in 0..n_nodes_last {
        let node = &graph.graph[petgraph::graph::NodeIndex::new(node_idx)];
        wtr.write_record(&[
            "node_auxin".to_string(),
            node.label.clone(),
            result.node_concentration(last_step, node_idx).to_string(),
        ])?;
    }

    // Edge transporters
    let edge_slice = result.edge_transporters(last_step);
    for edge_rel_idx in 0..result.n_edges(last_step) {
        let edge_idx = result.idx_to_edge[edge_rel_idx];
        let (src, tgt) = graph.graph.edge_endpoints(edge_idx).unwrap();
        let edge_id = format!("{}->{}", graph.graph[src].label, graph.graph[tgt].label);
        wtr.write_record(&[
            "edge_transporter".to_string(),
            edge_id,
            edge_slice[edge_rel_idx].to_string(),
        ])?;
    }

    wtr.flush()?;
    Ok(())
}

/// Export parameter scan results
/// Columns: alpha, beta, feedback_k, dt, total_time, canalization_detected, max_transporter
pub fn export_parameter_scan(
    results: &[(SimulationParams, bool, f64)],
    path: &Path,
) -> io::Result<()> {
    let file = File::create(path)?;
    let mut wtr = Writer::from_writer(file);

    wtr.write_record(&[
        "alpha".to_string(),
        "beta".to_string(),
        "feedback_k".to_string(),
        "dt".to_string(),
        "total_time".to_string(),
        "canalization".to_string(),
        "max_transporter".to_string(),
    ])?;

    for (params, canalization, max_t) in results {
        wtr.write_record(&[
            params.alpha.to_string(),
            params.beta.to_string(),
            params.feedback_k.to_string(),
            params.dt.to_string(),
            params.total_time.to_string(),
            (if *canalization { "1" } else { "0" }).to_string(),
            max_t.to_string(),
        ])?;
    }

    wtr.flush()?;
    Ok(())
}

/// Export graph topology for visualization
/// Nodes: id, label, tissue_type, x, y, z, auxin (final)
/// Edges: source_id, target_id, transporter_strength (final)
pub fn export_graph_topology(
    graph: &PlantGraph,
    path_nodes: &Path,
    path_edges: &Path,
) -> io::Result<()> {
    // Nodes
    {
        let file = File::create(path_nodes)?;
        let mut wtr = Writer::from_writer(file);
        wtr.write_record(&[
            "id".to_string(), "label".to_string(), "tissue_type".to_string(),
            "x".to_string(), "y".to_string(), "z".to_string(), "auxin".to_string(),
            "nitrogen".to_string(), "phosphorus".to_string(), "potassium".to_string(),
            "calcium".to_string(), "iron".to_string(), "manganese".to_string(),
        ])?;

        for (i, node) in graph.graph.node_weights().enumerate() {
            wtr.write_record(&[
                i.to_string(),
                node.label.clone(),
                node.tissue_type.to_string(),
                node.position[0].to_string(),
                node.position[1].to_string(),
                node.position[2].to_string(),
                node.auxin.to_string(),
                node.nutrients.nitrogen.to_string(),
                node.nutrients.phosphorus.to_string(),
                node.nutrients.potassium.to_string(),
                node.nutrients.calcium.to_string(),
                node.nutrients.iron.to_string(),
                node.nutrients.manganese.to_string(),
            ])?;
        }
        wtr.flush()?;
    }

    // Edges
    {
        let file = File::create(path_edges)?;
        let mut wtr = Writer::from_writer(file);
        wtr.write_record(&[
            "source_id".to_string(),
            "target_id".to_string(),
            "transporter_strength".to_string(),
        ])?;

        for edge in graph.graph.edge_indices() {
            let (src, tgt) = graph.graph.edge_endpoints(edge).unwrap();
            wtr.write_record(&[
                src.index().to_string(),
                tgt.index().to_string(),
                graph.graph[edge].transporter_strength.to_string(),
            ])?;
        }
        wtr.flush()?;
    }

    Ok(())
}

/// Export simulation parameters as JSON for reproducibility.
pub fn export_params_json(params: &crate::graph::SimulationParams, path: &Path) -> io::Result<()> {
    let file = File::create(path)?;
    serde_json::to_writer_pretty(file, params)?;
    Ok(())
}

// =============================================================================
// UNIT TESTS
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feedback::FeedbackFunction;
    use crate::graph::SimulationParams;
    use crate::preset_graphs::linear_3_node;
    use crate::simulation::run_simulation;
    use std::path::PathBuf;

    fn tmp_path(name: &str) -> PathBuf {
        std::env::temp_dir().join(name)
    }

    #[test]
    fn test_export_full_history() {
        let graph = linear_3_node(SimulationParams::default_canalization());
        let feedback = FeedbackFunction::Quadratic { k: 0.3 };
        let result = run_simulation(&graph, feedback);

        let path = tmp_path("test_history.csv");
        export_full_history(&result, &graph, &path).unwrap();
        assert!(path.exists());
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn test_export_final_state() {
        let graph = linear_3_node(SimulationParams::default_canalization());
        let feedback = FeedbackFunction::Quadratic { k: 0.3 };
        let result = run_simulation(&graph, feedback);

        let path = tmp_path("test_final.csv");
        export_final_state(&result, &graph, &path).unwrap();
        assert!(path.exists());
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn test_export_topology() {
        let graph = linear_3_node(SimulationParams::default_canalization());

        let path_nodes = tmp_path("test_nodes.csv");
        let path_edges = tmp_path("test_edges.csv");
        export_graph_topology(&graph, &path_nodes, &path_edges).unwrap();
        assert!(path_nodes.exists());
        assert!(path_edges.exists());
        let _ = std::fs::remove_file(path_nodes);
        let _ = std::fs::remove_file(path_edges);
    }
}
