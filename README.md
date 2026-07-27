# Capsicum FSPM — Functional-Structural Plant Model in Rust

A simulation engine for auxin transport canalization in growing pepper (*Capsicum*) plants, implemented in Rust. Models how the plant hormone auxin flows through a growing shoot architecture and self-organizes into discrete vascular strands via positive feedback (canalization hypothesis).

## What This Demonstrates

| Skill | How |
|-------|-----|
| **Rust** | Zero-cost abstractions, ownership model, trait dispatch, generics |
| **Graph algorithms** | Directed graph with `petgraph` — dynamic node/edge addition, topological iteration |
| **Numerical computing** | Custom RK4 ODE integrator, coupled state vectors (node auxin + edge transporters) |
| **CLI design** | `clap` with subcommands (`run`, `sweep`, `grow`), parameter presets |
| **Serialization** | `serde`/`serde_json` for graph snapshot export, `csv` for time-series history |
| **Visualization** | `plotters`-based standalone binary (`capsicum-visualize`) — metric charts + graph snapshots |
| **Web API + UI** | `axum` HTTP server with REST endpoints, 3D graph viewer (three.js), live metrics charts (Chart.js) |
| **Modular architecture** | 8 modules with clear separation of concerns; library + 4 binary targets |
| **Testing** | 22 unit tests covering feedback functions, graph construction, simulation, growth, branching, and export |
| **Scientific computing** | ODE modeling of biological transport networks with nonlinear feedback |
| **Organ phenology** | Leaf primordium expansion, aging, senescence; fruit initiation from mature meristems |
| **Multi-nutrient transport** | Passive N/P/K diffusion with root Michaelis-Menten uptake; directional Ca xylem transport driven by transpiration |
| **Nutrient stress model** | Stress factors modulate growth/degradation rates; low soil Ca → fruit-specific stress (blossom-end-rot mechanism) |
| **Web UI with 3D stress viz** | Three.js viewer colours nodes by tissue type × stress factor; controls for soil nutrients, fruit interval |

## Project Structure

```
src/
├── lib.rs              — Public API, module re-exports
├── main.rs             — CLI entry point (capsicum-fspm binary)
├── server.rs           — Axum HTTP server with REST API
├── graph.rs            — PlantGraph, TissueNode, TransportEdge, SimulationParams
├── simulation.rs       — State vector construction, RK4 integration, flux computation
├── feedback.rs         — Nonlinear canalization feedback functions (Hill, sigmoid, piecewise)
├── growth.rs           — Dynamic graph growth: apical elongation + lateral branching
├── export.rs           — CSV/JSON export for metrics, history, topology, snapshots
├── preset_graphs.rs    — Predefined graph topologies (linear, Y-shaped, binary tree, etc.)
bin/
├── serve.rs            — Web server binary (capsicum-serve)
├── visualize.rs        — Standalone visualization binary (capsicum-visualize)
└── generate.rs         — Graph generator binary (generate-graph)
static/
└── index.html          — Web UI with Chart.js metrics + three.js 3D viewer
```

## Quick Start

```bash
# Build
cargo build --release

# Run a static simulation on a Y-shaped graph
cargo run --bin capsicum-fspm -- run --preset y-shaped --output ./out

# Run with dynamic growth (apical elongation + branching every 5 events)
cargo run --bin capsicum-fspm -- grow \
  --total-time 30.0 --growth-interval 1.5 --extension-length 1.2 \
  --branch-interval 5 --branch-angle-deg 45 --output ./out_grow

# Parameter sweep across alpha values
cargo run --bin capsicum-fspm -- sweep --alpha-start 0.5 --alpha-end 5.0 --steps 10

# Visualize results
cargo run --bin capsicum-visualize -- plot-metrics --input ./out/metrics.csv
cargo run --bin capsicum-visualize -- plot-graph --input ./out/final_graph.json

# Launch web UI with 3D viewer and live charts
cargo run --bin capsicum-serve
# Open http://127.0.0.1:8080 in your browser
```

## Growth Model

The simulation alternates between:
1. **RK4 integration** of auxin transport dynamics (node concentrations, edge transporter strengths)
2. **Growth events** — apical meristems create new internodes; lateral meristems branch at configurable angles

Growth is fully dynamic: the graph (nodes and edges) expands at runtime without recompilation. Old edges are preserved but their transporter strength is zeroed out, maintaining stable indices for the state vector.

## Output

- `metrics.csv` — canalization index, total auxin, max transporter strength per timestep
- `full_history.csv` — complete time-series of all node concentrations and edge strengths
- `final_graph.json` — serialized final PlantGraph (for visualization or further analysis)
- `nodes.csv` / `edges.csv` — final topology in readable format
- `params.json` — simulation parameters for reproducibility

## Status

**Work in progress.** Core auxin transport and canalization work correctly. Growth dynamics (apical elongation, branching) are implemented. Planned next steps:

- Gravitropism — asymmetric PIN polarization in response to gravity vector
- Realistic 3D geometry with angles and internode lengths
- Improved lateral branching with auxin-dependent outgrowth (apical dominance)
- Performance optimization for larger simulations
- Tissue-level Ca distribution and blossom-end rot validation
- Realistic 3D fruit geometry in web viewer

## Requirements

- Rust 1.70+ (edition 2024)
- Dependencies: petgraph, nalgebra, serde, csv, clap, plotters (see Cargo.toml)

## License

MIT
