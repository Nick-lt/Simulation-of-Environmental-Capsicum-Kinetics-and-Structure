use capsicum_fspm::feedback::FeedbackFunction;
use capsicum_fspm::graph::{PlantGraph, SimulationParams};
use capsicum_fspm::preset_graphs;
use capsicum_fspm::simulation::run_simulation;
use capsicum_fspm::validation::{validate_feedback, validate_growth, validate_sim_params};
use capsicum_fspm::growth::{GrowthConfig, run_simulation_with_growth};
use capsicum_fspm::export::{
    export_full_history, export_final_state, export_graph_topology, export_params_json,
    export_graph_json, export_metrics_csv,
};
use clap::{Parser, Subcommand, ValueEnum};
use std::path::PathBuf;
use std::time::Instant;

#[derive(Parser)]
#[command(name = "capsicum-fspm")]
#[command(about = "Mechanistic Functional-Structural Plant Model for Capsicum")]
#[command(version)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Diagnoza uprawy: warunki z pliku JSON → problemy, objawy, zalecenia
    Diagnose {
        /// Plik z opisem uprawy; wzór daje `--template`
        #[arg(required_unless_present = "template")]
        input: Option<PathBuf>,
        /// Wypisz wzór pliku i zakończ
        #[arg(long)]
        template: bool,
        /// Pełny raport jako JSON (z przebiegiem dzień po dniu)
        #[arg(long)]
        json: bool,
    },
    /// Run simulation on a preset graph
    Run {
        /// Preset graph type
        #[arg(value_enum)]
        preset: Preset,
        /// Feedback function type
        #[arg(long, value_enum, default_value = "quadratic")]
        feedback: FeedbackType,
        /// Threshold parameter k in feedback function
        #[arg(long, default_value_t = 0.3)]
        feedback_k: f64,
        /// Transporter polarization rate α
        #[arg(long, default_value_t = 2.0)]
        alpha: f64,
        /// Transporter decay rate β
        #[arg(long, default_value_t = 0.5)]
        beta: f64,
        /// Time step Δt
        #[arg(long, default_value_t = 0.01)]
        dt: f64,
        /// Total simulation time
        #[arg(long, default_value_t = 100.0)]
        total_time: f64,
        /// Export interval (steps)
        #[arg(long, default_value_t = 10)]
        export_interval: usize,
        /// Random seed
        #[arg(long)]
        seed: Option<u64>,
        /// Output directory for CSV files
        #[arg(short, long, default_value = "./output")]
        output: PathBuf,
        /// Export the full history (true) or the final state only (false)
        #[arg(long, default_value_t = true, action = clap::ArgAction::Set)]
        full_history: bool,
        /// Hill coefficient (for hill feedback)
        #[arg(long, default_value_t = 2.0)]
        hill_n: f64,
        /// Sigmoid width (for sigmoid feedback)
        #[arg(long, default_value_t = 0.1)]
        sigmoid_w: f64,
    },
    /// Run parameter sweep to find canalization regime
    Sweep {
        /// Preset graph type
        #[arg(value_enum)]
        preset: Preset,
        /// Number of alpha values to test
        #[arg(long, default_value_t = 10)]
        n_alpha: usize,
        /// Number of beta values to test
        #[arg(long, default_value_t = 10)]
        n_beta: usize,
        /// Min alpha
        #[arg(long, default_value_t = 0.5)]
        alpha_min: f64,
        /// Max alpha
        #[arg(long, default_value_t = 5.0)]
        alpha_max: f64,
        /// Min beta
        #[arg(long, default_value_t = 0.1)]
        beta_min: f64,
        /// Max beta
        #[arg(long, default_value_t = 2.0)]
        beta_max: f64,
        /// Output CSV path
        #[arg(short, long, default_value = "./sweep_results.csv")]
        output: PathBuf,
    },
    /// Run simulation with dynamic apical growth
    Grow {
        /// Feedback function type
        #[arg(long, value_enum, default_value = "quadratic")]
        feedback: FeedbackType,
        /// Threshold parameter k in feedback function
        #[arg(long, default_value_t = 0.3)]
        feedback_k: f64,
        /// Transporter polarization rate α
        #[arg(long, default_value_t = 2.0)]
        alpha: f64,
        /// Transporter decay rate β
        #[arg(long, default_value_t = 0.5)]
        beta: f64,
        /// Time step Δt
        #[arg(long, default_value_t = 0.01)]
        dt: f64,
        /// Total simulation time
        #[arg(long, default_value_t = 20.0)]
        total_time: f64,
        /// Export interval (steps)
        #[arg(long, default_value_t = 10)]
        export_interval: usize,
        /// Random seed
        #[arg(long)]
        seed: Option<u64>,
        /// Output directory for CSV files
        #[arg(short, long, default_value = "./output_growth")]
        output: PathBuf,
        /// Time between growth events (seconds)
        #[arg(long, default_value_t = 1.0)]
        growth_interval: f64,
        /// Extension length per growth event (mm)
        #[arg(long, default_value_t = 1.0)]
        extension_length: f64,
        /// Initial auxin fraction for new nodes
        #[arg(long, default_value_t = 0.1)]
        new_node_auxin_fraction: f64,
        /// Initial transporter strength for new edges
        #[arg(long, default_value_t = 0.1)]
        new_edge_strength: f64,
        /// Growth events between lateral branching (0 = no branching)
        #[arg(long, default_value_t = 0)]
        branch_interval: usize,
        /// Branch angle from main axis in degrees
        #[arg(long, default_value_t = 45.0)]
        branch_angle_deg: f64,
        /// Graviceptive sensitivity β (dκ/dt = β·sin(θ − θ_target) − γ·κ)
        #[arg(long, default_value_t = 3.0)]
        graviceptive: f64,
        /// Proprioceptive sensitivity γ — must be > 1 for stability (dκ/dt = β·sin(θ − θ_target) − γ·κ)
        #[arg(long, default_value_t = 3.0)]
        proprioceptive: f64,
        /// Elongation zone length (mm) for B = β·Lgz/γ (target: 2–5)
        #[arg(long, default_value_t = 3.0)]
        elongation_zone_length_mm: f64,
        /// Hill coefficient (for hill feedback)
        #[arg(long, default_value_t = 2.0)]
        hill_n: f64,
        /// Sigmoid width (for sigmoid feedback)
        #[arg(long, default_value_t = 0.1)]
        sigmoid_w: f64,
        /// Use root growth model (apical-sensing AC, gravitropism toward gravity)
        #[arg(long, default_value_t = false)]
        root: bool,
        /// Growth events between fruit set at forks (0 = no fruit)
        #[arg(long, default_value_t = 0)]
        fruit_interval: usize,
        /// Do not form a leaf at every new node
        #[arg(long, default_value_t = false)]
        no_leaves: bool,
        /// Soil nitrogen level (relative; 5 = fertile)
        #[arg(long, default_value_t = 5.0)]
        soil_n: f64,
        /// Soil phosphorus level (relative; 2 = fertile)
        #[arg(long, default_value_t = 2.0)]
        soil_p: f64,
        /// Soil potassium level (relative; 3 = fertile)
        #[arg(long, default_value_t = 3.0)]
        soil_k: f64,
        /// Soil calcium level (relative; 2 = fertile)
        #[arg(long, default_value_t = 2.0)]
        soil_ca: f64,
    },
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, PartialOrd, Ord, ValueEnum)]
enum Preset {
    /// 3-node linear chain (unit test)
    Linear3,
    /// Y-shaped with 2 competing sinks
    YShaped,
    /// Apical bud with 4 primordia
    ApicalBud,
    /// 3-level binary tree (15 nodes)
    BinaryTree,
    /// 5x5 grid tissue
    Grid,
    /// Growing root (apical-sensing AC model, gravitropism toward gravity)
    Root,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, PartialOrd, Ord, ValueEnum)]
enum FeedbackType {
    /// Quadratic: f^2/(k^2+f^2)
    Quadratic,
    /// Hill function with configurable n
    Hill,
    /// Sigmoid: 0.5*(1+tanh((|f|-k)/w))
    Sigmoid,
    /// Piecewise linear with dead zone
    Piecewise,
}

fn build_preset(preset: Preset, params: SimulationParams) -> PlantGraph {
    match preset {
        Preset::Linear3 => preset_graphs::linear_3_node(params),
        Preset::YShaped => preset_graphs::y_shaped_5_node(params),
        Preset::ApicalBud => preset_graphs::apical_bud_7_node(params),
        Preset::BinaryTree => preset_graphs::generate_binary_tree(3, params),
        Preset::Grid => preset_graphs::generate_grid_tissue(5, 5, params),
        Preset::Root => preset_graphs::growing_root_2_node(params),
    }
}

fn build_feedback(ft: FeedbackType, k: f64, hill_n: f64, sigmoid_w: f64) -> FeedbackFunction {
    match ft {
        FeedbackType::Quadratic => FeedbackFunction::Quadratic { k },
        FeedbackType::Hill => FeedbackFunction::Hill { k, n: hill_n },
        FeedbackType::Sigmoid => FeedbackFunction::Sigmoid { k, w: sigmoid_w },
        FeedbackType::Piecewise => FeedbackFunction::PiecewiseLinear {
            k_low: k * 0.5,
            k_high: k * 1.5,
        },
    }
}

fn or_exit<T>(r: Result<T, String>) -> T {
    r.unwrap_or_else(|e| {
        eprintln!("Error: {e}");
        std::process::exit(2);
    })
}

fn main() {
    let cli = Cli::parse();

    match cli.command {
        Commands::Diagnose { input, template, json } => {
            if template {
                println!("{}", serde_json::to_string_pretty(&capsicum_fspm::crop::Cultivation::default()).unwrap());
                return;
            }
            let path = input.expect("clap requires it without --template");
            let text = or_exit(std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display())));
            let cultivation = or_exit(serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display())));
            let report = or_exit(capsicum_fspm::diagnosis::diagnose(&cultivation));
            if json {
                println!("{}", serde_json::to_string_pretty(&report).unwrap());
            } else {
                print!("{}", capsicum_fspm::diagnosis::render_text(&report));
            }
        }
        Commands::Run {
            preset,
            feedback,
            feedback_k,
            alpha,
            beta,
            dt,
            total_time,
            export_interval,
            seed,
            output,
            full_history,
            hill_n,
            sigmoid_w,
        } => {
            println!("═══════════════════════════════════════════════════════════");
            println!("  Capsicum FSPM — Auxin Transport Simulator");
            println!("═══════════════════════════════════════════════════════════");
            println!("  Preset: {:?}", preset);
            println!("  Feedback: {:?}", feedback);
            println!("  Parameters: α={}, β={}, k={}, dt={}, T={}", alpha, beta, feedback_k, dt, total_time);
            println!("  Export interval: {} steps", export_interval);
            println!("  Output dir: {}", output.display());
            println!("═══════════════════════════════════════════════════════════\n");

            let params = SimulationParams {
                alpha,
                beta,
                feedback_k,
                dt,
                total_time,
                export_interval,
                seed,
            };

            or_exit(validate_sim_params(&params));
            let mut graph = build_preset(preset, params);

            // Apply stochastic initialization if seed provided
            if let Some(s) = seed {
                graph.perturb_auxin(0.05, s);
            }

            let feedback_fn = build_feedback(feedback, feedback_k, hill_n, sigmoid_w);
            or_exit(validate_feedback(&feedback_fn));

            let start = Instant::now();
            let result = run_simulation(&graph, feedback_fn);
            let elapsed = start.elapsed();
            // Everything exported below describes the end of the run
            result.write_final_state(&mut graph);

            println!("Simulation completed in {:?}", elapsed);
            println!("  Time steps exported: {}", result.times.len());
            println!("  Nodes: {}, Edges: {}", result.final_n_nodes(), result.final_n_edges());

            // Canalization check
            let canalized = result.check_canalization(result.times.len() - 1, 0.8);
            if !canalized.is_empty() {
                println!("  ✓ Canalization detected! {} dominant edges", canalized.len());
            } else {
                println!("  ✗ No canalization (try adjusting α/β/feedback_k)");
            }

            // Export
            std::fs::create_dir_all(&output).unwrap_or_else(|_| {
                println!("Warning: could not create output directory");
            });

            let feedback_name = match feedback {
                FeedbackType::Quadratic => "quadratic",
                FeedbackType::Hill => "hill",
                FeedbackType::Sigmoid => "sigmoid",
                FeedbackType::Piecewise => "piecewise",
            };

            let _sim_file = if full_history {
                let p = output.join(format!(
                    "history_{:?}_a{}_b{}_k{}_{}.csv",
                    preset, alpha, beta, feedback_k, feedback_name
                ));
                export_full_history(&result, &graph, &p).unwrap();
                println!("  Full history exported: {}", p.display());
                p
            } else {
                let p = output.join(format!(
                    "final_{:?}_a{}_b{}_k{}_{}.csv",
                    preset, alpha, beta, feedback_k, feedback_name
                ));
                export_final_state(&result, &graph, &p).unwrap();
                println!("  Final state exported: {}", p.display());
                p
            };

            // Export topology
            let nodes_file = output.join(format!("nodes_{:?}.csv", preset));
            let edges_file = output.join(format!("edges_{:?}.csv", preset));
            export_graph_topology(&graph, &nodes_file, &edges_file).unwrap();
            println!("  Topology exported: {}, {}", nodes_file.display(), edges_file.display());

            // Export parameters
            let params_file = output.join("params.json");
            export_params_json(&params, &params_file).unwrap();
            println!("  Parameters exported: {}", params_file.display());

            // Export metrics (lightweight per-step summary)
            let metrics_file = output.join("metrics.csv");
            export_metrics_csv(&result, &metrics_file).unwrap();
            println!("  Metrics exported: {}", metrics_file.display());

            // Export final graph state as JSON for visualization
            let graph_json = output.join("final_graph.json");
            export_graph_json(&graph, &graph_json).unwrap();
            println!("  Graph state exported: {}", graph_json.display());

            println!("\nDone. Results in: {}", output.display());
        }

        Commands::Sweep {
            preset,
            n_alpha,
            n_beta,
            alpha_min,
            alpha_max,
            beta_min,
            beta_max,
            output,
        } => {
            println!("═══════════════════════════════════════════════════════════");
            println!("  Parameter Sweep — Finding Canalization Regime");
            println!("═══════════════════════════════════════════════════════════");
            println!("  Grid: {}×{} (α×β)", n_alpha, n_beta);
            println!("  α: {} to {}", alpha_min, alpha_max);
            println!("  β: {} to {}", beta_min, beta_max);
            println!("═══════════════════════════════════════════════════════════\n");

            let mut sweep_results = Vec::new();

            for ai in 0..n_alpha {
                let alpha = alpha_min + (alpha_max - alpha_min) * ai as f64 / (n_alpha as f64 - 1.0).max(1.0);
                for bi in 0..n_beta {
                    let beta = beta_min + (beta_max - beta_min) * bi as f64 / (n_beta as f64 - 1.0).max(1.0);

                    let params = SimulationParams::default_canalization()
                        .with_alpha(alpha)
                        .with_beta(beta)
                        .with_total_time(50.0);
                    or_exit(validate_sim_params(&params));

                    let mut graph = build_preset(preset, params);
                    graph.perturb_auxin(0.05, 42);

                    let feedback = FeedbackFunction::Quadratic { k: params.feedback_k };
                    let result = run_simulation(&graph, feedback);

                    let canalized = result.check_canalization(result.times.len() - 1, 0.8);
                    let max_t = result.edge_transporters(result.times.len() - 1)
                        .iter().fold(0.0f64, |a, &b| a.max(b));

                    sweep_results.push((params, !canalized.is_empty(), max_t));
                }
            }

            capsicum_fspm::export::export_parameter_scan(&sweep_results, &output).unwrap();
            println!("  Sweep complete: {} parameter combinations tested", sweep_results.len());
            let n_canalized = sweep_results.iter().filter(|(_, c, _)| *c).count();
            println!("  Canalization detected in {}/{} cases", n_canalized, sweep_results.len());
            println!("  Results exported: {}", output.display());
        }

        Commands::Grow {
            feedback,
            feedback_k,
            alpha,
            beta,
            dt,
            total_time,
            export_interval,
            seed,
            output,
            growth_interval,
            extension_length,
            new_node_auxin_fraction,
            new_edge_strength,
            branch_interval,
            branch_angle_deg,
            graviceptive,
            proprioceptive,
            elongation_zone_length_mm,
            hill_n,
            sigmoid_w,
            root,
            fruit_interval,
            no_leaves,
            soil_n,
            soil_p,
            soil_k,
            soil_ca,
        } => {
            // Literature-backed root parameters replace the shoot ones with --root
            let (graviceptive, proprioceptive, elongation_zone_length_mm) = if root {
                use capsicum_fspm::gravitropism::root_params::*;
                (GRAVICEPTIVE, PROPRIOCEPTIVE, GROWTH_ZONE_MM)
            } else {
                (graviceptive, proprioceptive, elongation_zone_length_mm)
            };
            println!("═══════════════════════════════════════════════════════════");
            println!("  Capsicum FSPM — Dynamic Growth Simulation");
            println!("═══════════════════════════════════════════════════════════");
            println!("  Feedback: {:?}", feedback);
            println!("  Parameters: α={}, β={}, k={}, dt={}, T={}", alpha, beta, feedback_k, dt, total_time);
            println!("  Growth: interval={}s, extension={}mm", growth_interval, extension_length);
            if branch_interval > 0 {
                println!("  Branching: every {} events, angle={}°", branch_interval, branch_angle_deg);
            }
            if root {
                let eta = graviceptive * elongation_zone_length_mm / capsicum_fspm::gravitropism::root_params::RADIUS_UM * 1000.0;
                println!("  Root mode: apical-sensing AC model (Moulia et al.)");
                println!("  Gravitropism: β={}, γ={}, η={:.2}, r={:.0}μm, Lgz={:.2}mm",
                    graviceptive, proprioceptive, eta,
                    capsicum_fspm::gravitropism::root_params::RADIUS_UM,
                    elongation_zone_length_mm);
            } else if graviceptive > 0.0 {
                let b = graviceptive * elongation_zone_length_mm / proprioceptive;
                let tc = 1.0 / proprioceptive;
                println!("  Gravitropism: β={}, γ={}, B={:.2}, Tc={:.1}", graviceptive, proprioceptive, b, tc);
                if proprioceptive <= 1.0 {
                    println!("  WARNING: γ ≤ 1 — unstable (ACĖ model requires γ > 1)");
                }
                if !(2.0..=5.0).contains(&b) {
                    println!("  NOTE: B={:.1} outside literature range 2–5", b);
                }
            }
            println!("  Output dir: {}", output.display());
            println!("═══════════════════════════════════════════════════════════\n");

            let params = SimulationParams {
                alpha,
                beta,
                feedback_k,
                dt,
                total_time,
                export_interval,
                seed,
            };

            let mut graph = if root {
                preset_graphs::growing_root_2_node(params)
            } else {
                preset_graphs::seedling_4_node(params)
            };

            if let Some(s) = seed {
                graph.perturb_auxin(0.05, s);
            }

            let feedback_fn = build_feedback(feedback, feedback_k, hill_n, sigmoid_w);
            or_exit(validate_feedback(&feedback_fn));

            let growth_config = GrowthConfig {
                growth_interval,
                extension_length,
                new_node_auxin_fraction,
                new_edge_strength,
                branch_interval: if branch_interval > 0 { Some(branch_interval) } else { None },
                branch_angle: branch_angle_deg.to_radians(),
                graviceptive,
                proprioceptive,
                elongation_zone_length_mm,
                gravity_vector: capsicum_fspm::gravitropism::DEFAULT_GRAVITY,
                soil: capsicum_fspm::nutrients::SoilConcentration {
                    nitrogen: soil_n,
                    phosphorus: soil_p,
                    potassium: soil_k,
                    calcium: soil_ca,
                },
                gravitropic_pin: 0.0,
                fruit_interval: if fruit_interval > 0 { Some(fruit_interval) } else { None },
                leaves: !no_leaves,
            };
            or_exit(validate_sim_params(&params));
            or_exit(validate_growth(&params, &growth_config));

            let start = Instant::now();
            let result = run_simulation_with_growth(&mut graph, feedback_fn, &growth_config);
            let elapsed = start.elapsed();

            println!("Simulation completed in {:?}", elapsed);
            println!("  Total time steps: {}", result.times.len());
            println!("  Final graph: {} nodes, {} edges", graph.node_count(), graph.edge_count());
            println!("  Growth events: {}", (total_time / growth_interval + 1e-9).floor());

            // Canalization check on final state
            let canalized = result.check_canalization(result.times.len() - 1, 0.8);
            if !canalized.is_empty() {
                println!("  ✓ Canalization detected! {} dominant edges", canalized.len());
            } else {
                println!("  ✗ No canalization in final state");
            }

            // Export
            std::fs::create_dir_all(&output).unwrap_or_else(|_| {
                println!("Warning: could not create output directory");
            });

            let feedback_name = match feedback {
                FeedbackType::Quadratic => "quadratic",
                FeedbackType::Hill => "hill",
                FeedbackType::Sigmoid => "sigmoid",
                FeedbackType::Piecewise => "piecewise",
            };

            let history_file = output.join(format!("grow_history_a{}_b{}_k{}_{}.csv", alpha, beta, feedback_k, feedback_name));
            export_full_history(&result, &graph, &history_file).unwrap();
            println!("  History exported: {}", history_file.display());

            let nodes_file = output.join("grow_nodes.csv");
            let edges_file = output.join("grow_edges.csv");
            export_graph_topology(&graph, &nodes_file, &edges_file).unwrap();
            println!("  Topology exported: {}, {}", nodes_file.display(), edges_file.display());

            let params_file = output.join("params.json");
            export_params_json(&graph.params, &params_file).unwrap();

            let metrics_file = output.join("grow_metrics.csv");
            export_metrics_csv(&result, &metrics_file).unwrap();
            println!("  Metrics exported: {}", metrics_file.display());

            let graph_json = output.join("grow_final_graph.json");
            export_graph_json(&graph, &graph_json).unwrap();
            println!("  Final graph state exported: {}", graph_json.display());

            println!("\nDone. Results in: {}", output.display());
        }
    }
}
