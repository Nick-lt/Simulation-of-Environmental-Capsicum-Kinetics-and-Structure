use capsicum_fspm::graph::SimulationParams;
use capsicum_fspm::preset_graphs;
use capsicum_fspm::export::export_graph_topology;
use clap::Parser;
use std::path::PathBuf;

#[derive(Parser)]
#[command(name = "generate-graph")]
#[command(about = "Generate plant graph topologies for the Capsicum FSPM simulator")]
#[command(version)]
struct Cli {
    /// Type of graph to generate
    #[arg(value_enum)]
    graph_type: GraphType,

    /// Number of levels (for tree types)
    #[arg(short, long, default_value_t = 3)]
    levels: usize,

    /// Branching factor (for random tree)
    #[arg(short, long, default_value_t = 2)]
    branching: usize,

    /// Grid width (for grid type)
    #[arg(long, default_value_t = 5)]
    width: usize,

    /// Grid height (for grid type)
    #[arg(long, default_value_t = 5)]
    height: usize,

    /// Random seed
    #[arg(long, default_value_t = 42)]
    seed: u64,

    /// Output directory
    #[arg(short, long, default_value = "./graphs")]
    output: PathBuf,

    /// Graph label/prefix
    #[arg(short, long, default_value = "plant")]
    label: String,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, clap::ValueEnum)]
enum GraphType {
    /// Random tree with stochastic branching
    RandomTree,
    /// Deterministic binary tree
    BinaryTree,
    /// 2D grid tissue
    Grid,
    /// Y-shaped with competing sinks
    YShaped,
    /// Apical bud with radial primordia
    ApicalBud,
    /// Simple 3-node linear chain
    Linear3,
}

fn main() {
    let cli = Cli::parse();

    println!("═══════════════════════════════════════════════════════════");
    println!("  Capsicum FSPM — Graph Generator");
    println!("═══════════════════════════════════════════════════════════");
    println!("  Type: {:?}", cli.graph_type);
    println!("  Output: {}", cli.output.display());
    println!("═══════════════════════════════════════════════════════════\n");

    let params = SimulationParams::default_canalization();

    let graph = match cli.graph_type {
        GraphType::RandomTree => {
            println!("  Levels: {}, Branching factor: {}, Seed: {}", cli.levels, cli.branching, cli.seed);
            preset_graphs::generate_random_tree(cli.levels, cli.branching, params, cli.seed)
        }
        GraphType::BinaryTree => {
            println!("  Levels: {}", cli.levels);
            preset_graphs::generate_binary_tree(cli.levels, params)
        }
        GraphType::Grid => {
            println!("  Grid: {}×{}", cli.width, cli.height);
            preset_graphs::generate_grid_tissue(cli.width, cli.height, params)
        }
        GraphType::YShaped => {
            preset_graphs::y_shaped_5_node(params)
        }
        GraphType::ApicalBud => {
            preset_graphs::apical_bud_7_node(params)
        }
        GraphType::Linear3 => {
            preset_graphs::linear_3_node(params)
        }
    };

    println!("\n  Generated graph:");
    println!("    Nodes: {}", graph.node_count());
    println!("    Edges: {}", graph.edge_count());

    // Export
    std::fs::create_dir_all(&cli.output).unwrap_or_else(|_| {
        println!("Warning: could not create output directory");
    });

    let nodes_file = cli.output.join(format!("{}_nodes.csv", cli.label));
    let edges_file = cli.output.join(format!("{}_edges.csv", cli.label));

    export_graph_topology(&graph, &nodes_file, &edges_file).unwrap();

    println!("\n  Exported:");
    println!("    Nodes: {}", nodes_file.display());
    println!("    Edges: {}", edges_file.display());
    println!("\nDone.");
}
