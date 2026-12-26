# Capsicum FSPM

Simulates one pepper (*Capsicum*) plant in Rust. Two models share one plant graph:

- **Crop diagnosis** (real units): enter your light, water, soil, fertilizer and climate, get the
  limiting factors, the symptoms to expect, a comparison with what you see on your plant, and
  what each change would do. Leaf damage is not drawn by rule: water and nutrients flow through
  the veins of every leaf, and chlorosis or scorch appears where they run short or pile up, so
  several mistakes give overlapping symptoms. Roots grow through layers of medium with their own
  water, oxygen and salt, and rot, dry out, burn or circle the pot where conditions make them.
  The interface is in Polish. Equations, sources, assumptions and limits:
  [docs/MODEL.md](docs/MODEL.md) (Polish).
- **Auxin lab** (model units): how auxin flow organises itself into vascular strands by positive
  feedback (canalization), in fixed or growing shoots and roots.

## Quick start

```bash
cargo run --release --bin capsicum-serve
```

Open http://127.0.0.1:8080 (use `-- --port 9000` for another port). Everything is served locally;
no internet connection is needed.

### Diagnosis from the command line

```bash
cargo run --release --bin capsicum-fspm -- diagnose --template > uprawa.json
```

Edit the file (or use "Zapisz dane" in the web form, the format is the same), then:

```bash
cargo run --release --bin capsicum-fspm -- diagnose uprawa.json
```

Add `--json` for the full report with daily values. Missing fields take the template's values;
misspelled ones are rejected.

### Auxin model from the command line

```bash
cargo run --release --bin capsicum-fspm -- run y-shaped --output ./out
```

```bash
cargo run --release --bin capsicum-fspm -- grow --total-time 30 --branch-interval 5 --output ./out_grow
```

```bash
cargo run --release --bin capsicum-fspm -- sweep apical-bud --alpha-min 0.5 --alpha-max 5 --n-alpha 10
```

```bash
cargo run --release --bin capsicum-visualize -- plot-metrics --input ./out/metrics.csv
```

## Project structure

```
src/
├── crop.rs           Daily light, water, nutrient, pH and growth balance (real units)
├── diagnosis.rs      Issues, symptoms, comparison with the real plant, what-if plan
├── roots.rs          Root zone: water, salt, oxygen in 10 layers and a growing root network
├── canopy.rs         Leaves as individuals: light, sap and phloem of each one
├── blade.rs          Inside a leaf: water, nutrients, salt, turgor, pigments in ~1100 nodes
├── crop_graph.rs     Simulated crop → plant graph with organ health
├── graph.rs          PlantGraph, TissueNode, TransportEdge, SimulationParams
├── simulation.rs     Auxin fluxes, RK4 integration, canalization index
├── feedback.rs       Canalization feedback functions (quadratic, Hill, sigmoid, piecewise)
├── growth.rs         Elongation, branching, phyllotaxis, fruits
├── gravitropism.rs   Curvature control (graviception and proprioception)
├── phenology.rs      Leaf and fruit stages
├── nutrients.rs      Relative N/P/K/Ca transport in the auxin model
├── stress.rs         Nutrient stress of organs in the auxin model
├── preset_graphs.rs  Predefined topologies
├── validation.rs     Parameter checks
├── export.rs         CSV and JSON output
├── server.rs         HTTP API
└── bin/              serve, visualize, generate
static/               Web interface (three.js r128 is bundled)
tests/                cultivation (chemistry, diagnosis), regressions (auxin engine), Ca stress demo
```

## HTTP API

| Endpoint | Purpose |
|---|---|
| `GET /api/catalog` | Default cultivation, fertilizer types, symptoms |
| `POST /api/diagnose` | Cultivation JSON → report, daily values, plant snapshots |
| `POST /api/leaf` | `{cultivation, day, leaf}` → maps of nutrients, salt and water inside one leaf |
| `GET /api/presets` | Presets of the auxin lab |
| `POST /api/simulate/run`, `/api/simulate/grow` | Auxin simulations |

## Growth Model

The simulation alternates between:
1. **RK4 integration** of auxin transport dynamics (node concentrations, edge transporter strengths)
2. **Growth events** — apical meristems create new internodes; lateral meristems branch at configurable angles

Edges replaced during growth stay in the graph but are marked inactive and carry no flux, so indices remain stable.

## Output

- `metrics.csv` — canalization index, total auxin, max transporter strength per timestep
- `full_history.csv` — complete time-series of all node concentrations and edge strengths
- `final_graph.json` — serialized final PlantGraph (for visualization or further analysis)
- `nodes.csv` / `edges.csv` — final topology in readable format
- `params.json` — simulation parameters for reproducibility

## Limits

- The crop model has not been calibrated on a particular crop. Trust directions and comparisons
  more than absolute grams. Diseases, pests and pollination are not simulated.
- The auxin lab uses relative units; its soil levels are not mg/l.
- Auxin results do not influence the diagnosis.

## Requirements

Rust 1.87 or newer. Run the tests with `cargo test`.

## License

MIT
