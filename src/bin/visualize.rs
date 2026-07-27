use capsicum_fspm::graph::PlantGraph;
use clap::{Parser, Subcommand};
use plotters::prelude::*;
use std::fs::File;
use std::io::Read;
use std::path::PathBuf;

#[derive(Parser)]
#[command(name = "capsicum-visualize")]
#[command(about = "Visualize Capsicum FSPM simulation results")]
#[command(version)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Plot metrics (canalization_index, total_auxin) over time steps
    PlotMetrics {
        /// Input metrics CSV file
        #[arg(short, long, default_value = "./output/metrics.csv")]
        input: PathBuf,
        /// Output PNG file
        #[arg(short, long, default_value = "./output/metrics_plot.png")]
        output: PathBuf,
    },
    /// Plot graph snapshot (nodes and edges from final state)
    PlotGraph {
        /// Input JSON file with final PlantGraph state
        #[arg(short, long, default_value = "./output/final_graph.json")]
        input: PathBuf,
        /// Output PNG file
        #[arg(short, long, default_value = "./output/graph_snapshot.png")]
        output: PathBuf,
    },
}

/// Read metrics CSV into vectors
fn read_metrics(path: &PathBuf) -> Result<(Vec<usize>, Vec<f64>, Vec<f64>, Vec<f64>), String> {
    let mut file = File::open(path).map_err(|e| format!("Failed to open {}: {}", path.display(), e))?;
    let mut contents = String::new();
    file.read_to_string(&mut contents)
        .map_err(|e| format!("Failed to read {}: {}", path.display(), e))?;

    let mut reader = csv::Reader::from_reader(contents.as_bytes());
    let mut steps = Vec::new();
    let mut canalization = Vec::new();
    let mut total_auxin = Vec::new();
    let mut max_transporter = Vec::new();

    for result in reader.records() {
        let record = result.map_err(|e| format!("CSV error: {}", e))?;
        steps.push(
            record[0]
                .parse::<usize>()
                .map_err(|e| format!("Invalid step: {}", e))?,
        );
        canalization.push(
            record[1]
                .parse::<f64>()
                .map_err(|e| format!("Invalid canalization_index: {}", e))?,
        );
        total_auxin.push(
            record[2]
                .parse::<f64>()
                .map_err(|e| format!("Invalid total_auxin: {}", e))?,
        );
        max_transporter.push(
            record[3]
                .parse::<f64>()
                .map_err(|e| format!("Invalid max_transporter_strength: {}", e))?,
        );
    }

    Ok((steps, canalization, total_auxin, max_transporter))
}

fn plot_metrics(
    input: &PathBuf,
    output: &PathBuf,
) -> Result<(), Box<dyn std::error::Error>> {
    let (steps, canalization, total_auxin, _max_transporter) = read_metrics(input)?;

    if steps.is_empty() {
        return Err("No data in metrics file".into());
    }

    let max_step = steps[steps.len() - 1];
    let min_auxin = total_auxin.iter().cloned().fold(f64::INFINITY, f64::min);
    let max_auxin = total_auxin.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
    let auxin_margin = (max_auxin - min_auxin) * 0.1 + 0.5;
    let auxin_min = min_auxin - auxin_margin;
    let auxin_max = max_auxin + auxin_margin;

    let root = BitMapBackend::new(output.to_str().unwrap(), (900, 600)).into_drawing_area();
    root.fill(&WHITE)?;

    let (upper, lower) = root.split_vertically(300);

    // --- Top chart: Canalization Index ---
    let mut chart_upper = ChartBuilder::on(&upper)
        .caption("Simulation Metrics", ("sans-serif", 22))
        .margin(15)
        .x_label_area_size(0)
        .y_label_area_size(45)
        .build_cartesian_2d(0..max_step as u32, 0.0..1.05)?;

    chart_upper
        .configure_mesh()
        .y_desc("Canalization Index")
        .x_labels(10)
        .y_labels(6)
        .x_label_style(("sans-serif", 12))
        .y_label_style(("sans-serif", 12))
        .disable_x_mesh()
        .disable_x_axis()
        .draw()?;

    chart_upper
        .draw_series(LineSeries::new(
            steps.iter()
                .zip(canalization.iter())
                .map(|(&s, &c)| (s as u32, c)),
            &BLUE,
        ))?
        .label("Canalization Index")
        .legend(|(x, y)| PathElement::new(vec![(x, y), (x + 20, y)], &BLUE));

    chart_upper
        .configure_series_labels()
        .background_style(&WHITE.mix(0.8))
        .border_style(&BLACK)
        .position(SeriesLabelPosition::UpperLeft)
        .draw()?;

    // --- Bottom chart: Total Auxin ---
    let mut chart_lower = ChartBuilder::on(&lower)
        .margin(15)
        .x_label_area_size(35)
        .y_label_area_size(45)
        .build_cartesian_2d(0..max_step as u32, auxin_min..auxin_max)?;

    chart_lower
        .configure_mesh()
        .x_desc("Time Step")
        .y_desc("Total Auxin")
        .x_labels(10)
        .y_labels(6)
        .x_label_style(("sans-serif", 12))
        .y_label_style(("sans-serif", 12))
        .draw()?;

    chart_lower
        .draw_series(LineSeries::new(
            steps.iter()
                .zip(total_auxin.iter())
                .map(|(&s, &a)| (s as u32, a)),
            &RED,
        ))?
        .label("Total Auxin")
        .legend(|(x, y)| PathElement::new(vec![(x, y), (x + 20, y)], &RED));

    chart_lower
        .configure_series_labels()
        .background_style(&WHITE.mix(0.8))
        .border_style(&BLACK)
        .position(SeriesLabelPosition::UpperLeft)
        .draw()?;

    root.present()?;
    println!("  Metrics plot saved: {}", output.display());
    Ok(())
}

fn plot_graph(
    input: &PathBuf,
    output: &PathBuf,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut file = File::open(input)?;
    let mut contents = String::new();
    file.read_to_string(&mut contents)?;
    let graph: PlantGraph = serde_json::from_str(&contents)?;

    // Collect node positions (x, z) and auxin values
    let nodes: Vec<_> = graph
        .graph
        .node_weights()
        .map(|n| (n.position[0], n.position[2], n.auxin, n.label.clone()))
        .collect();

    // Collect edges: (src_x, src_z, tgt_x, tgt_z, strength)
    let edges: Vec<_> = graph
        .sorted_edges_by_strength()
        .iter()
        .map(|&(_edge_idx, strength, src_idx, tgt_idx)| {
            let src_node = &graph.graph[petgraph::graph::NodeIndex::new(src_idx)];
            let tgt_node = &graph.graph[petgraph::graph::NodeIndex::new(tgt_idx)];
            (
                src_node.position[0],
                src_node.position[2],
                tgt_node.position[0],
                tgt_node.position[2],
                strength,
            )
        })
        .collect();

    // Find bounds
    let min_x = nodes.iter().map(|n| n.0).fold(f64::INFINITY, f64::min) - 0.5;
    let max_x = nodes.iter().map(|n| n.0).fold(f64::NEG_INFINITY, f64::max) + 0.5;
    let min_z = nodes.iter().map(|n| n.1).fold(f64::INFINITY, f64::min) - 0.5;
    let max_z = nodes.iter().map(|n| n.1).fold(f64::NEG_INFINITY, f64::max) + 0.5;

    // Normalization
    let max_auxin = nodes
        .iter()
        .map(|n| n.2)
        .fold(0.0f64, |a, b| a.max(b))
        .max(1e-9);
    let max_strength = edges
        .iter()
        .map(|e| e.4)
        .fold(0.0f64, |a, b| a.max(b))
        .max(1e-9);

    let root = BitMapBackend::new(output.to_str().unwrap(), (800, 600)).into_drawing_area();
    root.fill(&WHITE)?;

    let mut chart = ChartBuilder::on(&root)
        .caption("Plant Graph — Canalization Snapshot", ("sans-serif", 20))
        .margin(15)
        .x_label_area_size(30)
        .y_label_area_size(30)
        .build_cartesian_2d(min_x..max_x, min_z..max_z)?;

    chart.configure_mesh().x_desc("X (mm)").y_desc("Z (mm)").draw()?;

    // Draw edges as lines with width scaled by transporter strength
    for (sx, sz, tx, tz, strength) in &edges {
        let width = (strength / max_strength * 7.0 + 1.0).max(1.0);
        let color = RGBColor(60, 140, 60);
        let style = ShapeStyle::from(&color).stroke_width(width as u32);
        chart.draw_series(std::iter::once(PathElement::new(
            vec![(*sx, *sz), (*tx, *tz)],
            style,
        )))?;
    }

    // Draw nodes as circles with color scaled by auxin concentration
    for (x, z, auxin, _label) in &nodes {
        let intensity = (auxin / max_auxin * 200.0) as u8;
        let intensity = intensity.min(200) + 55;
        let b_component = intensity.saturating_add(20).min(220);
        let fill_color = RGBColor(intensity, intensity, b_component);
        chart.draw_series(std::iter::once(Circle::new(
            (*x, *z),
            8,
            fill_color.filled(),
        )))?;
        chart.draw_series(std::iter::once(Circle::new(
            (*x, *z),
            8,
            BLACK.stroke_width(1),
        )))?;
    }

    // Draw labels
    for (x, z, _auxin, label) in &nodes {
        chart.draw_series(std::iter::once(Text::new(
            label.clone(),
            (*x + 0.15, *z + 0.15),
            ("sans-serif", 12).into_font(),
        )))?;
    }

    root.present()?;
    println!("  Graph snapshot saved: {}", output.display());
    Ok(())
}

fn main() {
    let cli = Cli::parse();

    match cli.command {
        Commands::PlotMetrics { input, output } => {
            println!("═══════════════════════════════════════════════════════════");
            println!("  Capsicum FSPM — Metrics Plot");
            println!("═══════════════════════════════════════════════════════════");
            println!("  Input:  {}", input.display());
            println!("  Output: {}", output.display());
            println!("═══════════════════════════════════════════════════════════\n");

            if let Err(e) = plot_metrics(&input, &output) {
                eprintln!("Error: {}", e);
                std::process::exit(1);
            }
        }
        Commands::PlotGraph { input, output } => {
            println!("═══════════════════════════════════════════════════════════");
            println!("  Capsicum FSPM — Graph Snapshot");
            println!("═══════════════════════════════════════════════════════════");
            println!("  Input:  {}", input.display());
            println!("  Output: {}", output.display());
            println!("═══════════════════════════════════════════════════════════\n");

            if let Err(e) = plot_graph(&input, &output) {
                eprintln!("Error: {}", e);
                std::process::exit(1);
            }
        }
    }
}
