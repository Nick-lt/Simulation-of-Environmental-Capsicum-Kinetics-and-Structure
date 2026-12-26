use axum::{
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use tower_http::cors::{Any, CorsLayer};
use tower_http::services::ServeDir;

use crate::feedback::FeedbackFunction;
use crate::graph::{PlantGraph, SimulationParams};
use crate::growth::{GrowthConfig, run_simulation_with_growth};
use crate::preset_graphs;
use crate::simulation::run_simulation;
use crate::validation::{validate_feedback, validate_growth, validate_sim_params};

/// Server configuration
#[derive(Debug, Clone)]
pub struct ServerConfig {
    pub host: String,
    pub port: u16,
    pub static_dir: String,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            host: "127.0.0.1".to_string(),
            port: 8080,
            static_dir: "static".to_string(),
        }
    }
}

// ── Shared feedback parameters ─────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub struct FeedbackParams {
    pub feedback_k: f64,
    pub feedback_type: String,
    pub hill_n: Option<f64>,
    pub sigmoid_w: Option<f64>,
}

fn build_feedback(p: &FeedbackParams) -> Result<FeedbackFunction, String> {
    let feedback = match p.feedback_type.as_str() {
        "quadratic" => FeedbackFunction::Quadratic { k: p.feedback_k },
        "hill" => FeedbackFunction::Hill {
            k: p.feedback_k,
            n: p.hill_n.unwrap_or(2.0),
        },
        "sigmoid" => FeedbackFunction::Sigmoid {
            k: p.feedback_k,
            w: p.sigmoid_w.unwrap_or(0.1),
        },
        "piecewise" => FeedbackFunction::PiecewiseLinear {
            k_low: p.feedback_k * 0.5,
            k_high: p.feedback_k * 1.5,
        },
        other => {
            return Err(format!(
                "Unknown feedback type: {other}. Use: quadratic, hill, sigmoid, piecewise"
            ))
        }
    };
    validate_feedback(&feedback)?;
    Ok(feedback)
}

// ── Request types ──────────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub struct SimulateRequest {
    pub preset: String,
    pub alpha: f64,
    pub beta: f64,
    pub dt: f64,
    pub total_time: f64,
    pub seed: Option<u64>,
    #[serde(flatten)]
    pub feedback: FeedbackParams,
    pub export_interval: Option<usize>,
}

#[derive(Debug, Deserialize)]
pub struct GrowRequest {
    pub alpha: f64,
    pub beta: f64,
    pub dt: f64,
    pub total_time: f64,
    pub seed: Option<u64>,
    #[serde(flatten)]
    pub feedback: FeedbackParams,
    pub export_interval: Option<usize>,
    pub growth_interval: f64,
    pub extension_length: f64,
    pub new_node_auxin_fraction: Option<f64>,
    pub new_edge_strength: Option<f64>,
    pub branch_interval: Option<usize>,
    pub branch_angle_deg: Option<f64>,
    pub graviceptive: Option<f64>,
    pub proprioceptive: Option<f64>,
    pub gravitropic_pin: Option<f64>,
    pub elongation_zone_length_mm: Option<f64>,
    pub soil_n: Option<f64>,
    pub soil_p: Option<f64>,
    pub soil_k: Option<f64>,
    pub soil_ca: Option<f64>,
    pub fruit_interval: Option<usize>,
}

// ── Response types ─────────────────────────────────────────────────────────

#[derive(Debug, Serialize)]
pub struct MetricsPoint {
    pub step: usize,
    pub time: f64,
    pub canalization_index: f64,
    pub total_auxin: f64,
    pub max_transporter_strength: f64,
}

#[derive(Debug, Serialize)]
pub struct NodeData {
    pub id: usize,
    pub label: String,
    pub pos: [f64; 3],
    pub auxin: f64,
    pub tissue_type: String,
    pub stage: String,
    pub stress_factor: f64,
    pub production_rate: f64,
}

#[derive(Debug, Serialize)]
pub struct EdgeData {
    pub source: usize,
    pub target: usize,
    pub strength: f64,
    pub length: f64,
}

#[derive(Debug, Serialize)]
pub struct Graph3D {
    pub nodes: Vec<NodeData>,
    pub edges: Vec<EdgeData>,
}

#[derive(Debug, Serialize)]
pub struct SimulateResponse {
    pub metrics: Vec<MetricsPoint>,
    pub graph: Graph3D,
    pub final_n_nodes: usize,
    pub final_n_edges: usize,
    pub canalized: Vec<usize>,
}

#[derive(Debug, Serialize)]
pub struct ErrorResponse {
    pub error: String,
}

// ── Helpers ────────────────────────────────────────────────────────────────

fn bad_request(msg: impl Into<String>) -> axum::response::Response {
    (
        StatusCode::BAD_REQUEST,
        Json(ErrorResponse {
            error: msg.into(),
        }),
    )
        .into_response()
}

fn params_from_sim(req: &SimulateRequest) -> SimulationParams {
    SimulationParams {
        alpha: req.alpha,
        beta: req.beta,
        feedback_k: req.feedback.feedback_k,
        dt: req.dt,
        total_time: req.total_time,
        export_interval: req.export_interval.unwrap_or(10).max(1),
        seed: req.seed,
    }
}

fn params_from_grow(req: &GrowRequest) -> SimulationParams {
    SimulationParams {
        alpha: req.alpha,
        beta: req.beta,
        feedback_k: req.feedback.feedback_k,
        dt: req.dt,
        total_time: req.total_time,
        export_interval: req.export_interval.unwrap_or(10).max(1),
        seed: req.seed,
    }
}

fn build_graph_preset(preset: &str, params: SimulationParams) -> Result<PlantGraph, String> {
    match preset {
        "linear3" | "linear-3" | "linear_3_node" => Ok(preset_graphs::linear_3_node(params)),
        "y-shaped" | "y_shaped_5_node" => Ok(preset_graphs::y_shaped_5_node(params)),
        "apical-bud" | "apical_bud_7_node" => Ok(preset_graphs::apical_bud_7_node(params)),
        "growing-apex" | "growing_apex_2_node" => Ok(preset_graphs::growing_apex_2_node(params)),
        other => Err(format!(
            "Unknown preset: {other}. Use: linear3, y-shaped, apical-bud, growing-apex"
        )),
    }
}

fn compute_metrics(result: &crate::simulation::SimulationResult) -> Vec<MetricsPoint> {
    let mut metrics = Vec::with_capacity(result.times.len());
    for (step, &t) in result.times.iter().enumerate() {
        let n_nodes = result.n_nodes(step);
        let total_auxin: f64 = result.states[step][..n_nodes].iter().sum();
        let edge_slice = &result.states[step][n_nodes..];
        let max_t = edge_slice.iter().fold(0.0f64, |a, &b| a.max(b));
        let ci = crate::simulation::canalization_index(edge_slice);
        metrics.push(MetricsPoint {
            step,
            time: t,
            canalization_index: ci,
            total_auxin,
            max_transporter_strength: max_t,
        });
    }
    metrics
}

fn extract_graph_3d(graph: &PlantGraph) -> Graph3D {
    let nodes: Vec<NodeData> = graph
        .graph
        .node_indices()
        .map(|idx| {
            let n = &graph.graph[idx];
            NodeData {
                id: idx.index(),
                label: n.label.clone(),
                pos: n.position,
                auxin: n.auxin,
                tissue_type: n.tissue_type.to_string(),
                stage: format!("{:?}", n.stage),
                stress_factor: n.nutrient_stress_factor,
                production_rate: n.production_rate,
            }
        })
        .collect();

    let edges: Vec<EdgeData> = graph
        .graph
        .edge_indices()
        .filter(|&e| graph.graph[e].active)
        .map(|e| {
            let (s, t) = graph.graph.edge_endpoints(e).unwrap();
            let edge = &graph.graph[e];
            EdgeData {
                source: s.index(),
                target: t.index(),
                strength: edge.transporter_strength,
                length: edge.length,
            }
        })
        .collect();

    Graph3D { nodes, edges }
}

// ── Handlers ───────────────────────────────────────────────────────────────

async fn handle_simulate(
    Json(req): Json<SimulateRequest>,
) -> impl IntoResponse {
    let feedback = match build_feedback(&req.feedback) {
        Ok(f) => f,
        Err(e) => return bad_request(e),
    };
    let params = params_from_sim(&req);
    if let Err(e) = validate_sim_params(&params) {
        return bad_request(e);
    }
    let mut graph = match build_graph_preset(&req.preset, params) {
        Ok(g) => g,
        Err(e) => return bad_request(e),
    };
    if let Some(s) = req.seed {
        graph.perturb_auxin(0.05, s);
    }

    // A1: run CPU-bound simulation on blocking thread
    let sim_graph = graph.clone();
    let result = match tokio::task::spawn_blocking(move || run_simulation(&sim_graph, feedback))
        .await
    {
        Ok(r) => r,
        Err(e) => return bad_request(format!("Simulation task panicked: {e}")),
    };

    result.write_final_state(&mut graph);

    let metrics = compute_metrics(&result);
    let graph_3d = extract_graph_3d(&graph);
    let canalized = result.check_canalization(result.times.len() - 1, 0.8);

    (
        StatusCode::OK,
        Json(SimulateResponse {
            metrics,
            final_n_nodes: graph.node_count(),
            final_n_edges: graph_3d.edges.len(),
            graph: graph_3d,
            canalized,
        }),
    )
        .into_response()
}

async fn handle_grow(
    Json(req): Json<GrowRequest>,
) -> impl IntoResponse {
    let feedback = match build_feedback(&req.feedback) {
        Ok(f) => f,
        Err(e) => return bad_request(e),
    };
    let params = params_from_grow(&req);
    if let Err(e) = validate_sim_params(&params) {
        return bad_request(e);
    }

    let growth_config = GrowthConfig {
        growth_interval: req.growth_interval,
        extension_length: req.extension_length,
        new_node_auxin_fraction: req.new_node_auxin_fraction.unwrap_or(0.1),
        new_edge_strength: req.new_edge_strength.unwrap_or(0.1),
        branch_interval: req.branch_interval.filter(|&i| i > 0),
        branch_angle: req.branch_angle_deg.unwrap_or(45.0).to_radians(),
        graviceptive: req.graviceptive.unwrap_or(3.0),
        proprioceptive: req.proprioceptive.unwrap_or(3.0).max(1.01),
        elongation_zone_length_mm: req.elongation_zone_length_mm.unwrap_or(3.0),
        gravity_vector: crate::gravitropism::DEFAULT_GRAVITY,
        gravitropic_pin: req.gravitropic_pin.unwrap_or(0.0),
        leaves: true,
        soil: crate::nutrients::SoilConcentration {
            nitrogen: req.soil_n.unwrap_or(5.0),
            phosphorus: req.soil_p.unwrap_or(2.0),
            potassium: req.soil_k.unwrap_or(3.0),
            calcium: req.soil_ca.unwrap_or(2.0),
        },
        fruit_interval: req.fruit_interval.filter(|&i| i > 0),
    };

    if let Err(e) = validate_growth(&params, &growth_config) {
        return bad_request(e);
    }

    let mut graph = preset_graphs::seedling_4_node(params);
    if let Some(s) = req.seed {
        graph.perturb_auxin(0.05, s);
    }

    // A1: run CPU-bound growth simulation on blocking thread
    let (result, graph) = match tokio::task::spawn_blocking(move || {
        let result = run_simulation_with_growth(&mut graph, feedback, &growth_config);
        (result, graph)
    })
    .await
    {
        Ok(r) => r,
        Err(e) => return bad_request(format!("Growth simulation task panicked: {e}")),
    };

    let metrics = compute_metrics(&result);
    let graph_3d = extract_graph_3d(&graph);
    let canalized = result.check_canalization(result.times.len() - 1, 0.8);

    (
        StatusCode::OK,
        Json(SimulateResponse {
            metrics,
            final_n_nodes: graph.node_count(),
            final_n_edges: graph_3d.edges.len(),
            graph: graph_3d,
            canalized,
        }),
    )
        .into_response()
}

/// Snapshots of the simulated plant shown on the day slider
const SNAPSHOTS: u32 = 10;

#[derive(Debug, Serialize)]
pub struct Snapshot {
    pub day: u32,
    pub graph: Graph3D,
    pub organs: Vec<crate::crop_graph::OrganView>,
    pub roots: crate::roots::RootView,
    pub root_damage: Vec<crate::crop_graph::Damage>,
}

#[derive(Debug, Serialize)]
pub struct DiagnoseResponse {
    #[serde(flatten)]
    pub report: crate::diagnosis::Report,
    pub snapshots: Vec<Snapshot>,
}

fn run_diagnosis(c: crate::crop::Cultivation) -> Result<DiagnoseResponse, String> {
    let mut wanted: Vec<u32> = (1..=SNAPSHOTS).map(|i| i * c.days / SNAPSHOTS).filter(|&d| d > 0).collect();
    wanted.dedup();
    let crate::diagnosis::Examination { report, canopy, leaves, roots } = crate::diagnosis::examine(&c, &wanted)?;
    let snapshots = wanted
        .iter()
        .zip(&leaves)
        .zip(roots)
        .map(|((&day, leaves), roots)| {
            let today = &report.result.days[day as usize - 1];
            let (graph, organs) = crate::crop_graph::build(&c, today, &canopy, leaves, report.result.ber_share);
            let root_damage = crate::crop_graph::root_damage(&today.roots, c.medium.in_ground);
            Snapshot { day, graph: extract_graph_3d(&graph), organs, roots, root_damage }
        })
        .collect();
    Ok(DiagnoseResponse { report, snapshots })
}

#[derive(Debug, Deserialize)]
struct LeafRequest {
    cultivation: crate::crop::Cultivation,
    day: u32,
    /// `OrganView::leaf`
    leaf: usize,
}

/// One quantity in every node of a blade
#[derive(Debug, Serialize)]
struct LeafMap {
    label: &'static str,
    unit: &'static str,
    /// Content below which growth suffers
    critical: Option<f64>,
    values: Vec<f64>,
}

fn run_leaf(q: LeafRequest) -> Result<Vec<LeafMap>, String> {
    use crate::crop::{CRITICAL, FE};
    q.cultivation.validate()?;
    let r = crate::crop::simulate(&q.cultivation);
    let canopy = crate::canopy::Canopy::new(&q.cultivation, &r.days);
    if q.leaf >= canopy.leaves.len() || q.day > q.cultivation.days {
        return Err("Nie ma takiego liścia.".to_string());
    }
    let leaf = canopy.leaf(q.leaf, &[q.day]).remove(0).ok_or("Tego dnia liścia jeszcze nie było.")?;
    let today = canopy.leaves[q.leaf].on(q.day);
    let round = |x: f64| (x * 1000.0).round() / 1000.0;
    let map = |label, unit, critical, values: Vec<f64>| LeafMap { label, unit, critical, values: values.into_iter().map(round).collect() };
    let names = ["Azot (N)", "Fosfor (P)", "Potas (K)", "Wapń (Ca)", "Magnez (Mg)", "Żelazo (Fe)"];
    let mut maps: Vec<LeafMap> = (0..6)
        .map(|i| {
            let (unit, k) = if i == FE { ("ppm s.m.", 1000.0) } else { ("mg/g s.m.", 1.0) };
            map(names[i], unit, Some(CRITICAL[i] * k), leaf.content[i].iter().map(|x| x * k).collect())
        })
        .collect();
    let percent = |v: Vec<f64>| v.into_iter().map(|x| 100.0 * x).collect();
    maps.push(map("Sól w ścianach komórkowych", "mmol/l", None, leaf.apoplast.clone()));
    maps.push(map("Potencjał wody w południe", "MPa", None, crate::blade::blade().drop.iter().map(|d| today.potential - today.fall * d).collect()));
    maps.push(map("Turgor w południe", "MPa", None, leaf.turgor.clone()));
    maps.push(map("Chlorofil", "% zdrowego", None, percent(leaf.chlorophyll.clone())));
    maps.push(map("Martwa tkanka", "%", None, percent((0..leaf.turgor.len()).map(|x| leaf.dead_total(x)).collect())));
    Ok(maps)
}

/// Maps of nutrients, salt and water inside one leaf
async fn handle_leaf(body: axum::body::Bytes) -> axum::response::Response {
    let q = match serde_json::from_slice(&body) {
        Ok(q) => q,
        Err(e) => return bad_request(format!("Nieprawidłowe dane: {e}")),
    };
    match tokio::task::spawn_blocking(move || run_leaf(q)).await {
        Ok(Ok(r)) => Json(r).into_response(),
        Ok(Err(e)) => bad_request(e),
        Err(e) => bad_request(format!("Błąd symulacji: {e}")),
    }
}

async fn handle_diagnose(body: axum::body::Bytes) -> axum::response::Response {
    let cultivation = match serde_json::from_slice(&body) {
        Ok(c) => c,
        Err(e) => return bad_request(format!("Nieprawidłowe dane: {e}")),
    };
    match tokio::task::spawn_blocking(move || run_diagnosis(cultivation)).await {
        Ok(Ok(r)) => Json(r).into_response(),
        Ok(Err(e)) => bad_request(e),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse { error: format!("Błąd symulacji: {e}") }),
        )
            .into_response(),
    }
}

/// What the form needs: defaults, fertilizer types and symptom names
async fn handle_catalog() -> Json<serde_json::Value> {
    use crate::diagnosis::Symptom;
    let blade = crate::blade::blade();
    // What each shortage alone does to a leaf, as computed by the leaf model
    let example = |s: Symptom| s.case().map(|c| crate::crop_graph::tissue_code(&c.leaf(35)));
    Json(serde_json::json!({
        "blade": {"cell": blade.cell, "vein": blade.tissue.iter().map(|t| u8::from(matches!(t, crate::blade::Tissue::Midrib | crate::blade::Tissue::SideVein))).collect::<Vec<_>>()},
        "defaults": crate::crop::Cultivation::default(),
        "fertilizers": crate::crop::catalog(),
        "symptoms": Symptom::ALL.map(|s| serde_json::json!({"id": s, "label": s.label(), "example": example(s)})),
        "critical": crate::crop::CRITICAL,
    }))
}

async fn handle_health() -> Json<serde_json::Value> {
    Json(serde_json::json!({"status": "ok"}))
}

// A6 — /api/presets endpoint
async fn handle_presets() -> Json<serde_json::Value> {
    Json(serde_json::json!({
        "presets": [
            {"id": "linear3", "label": "Linear (3 nodes)"},
            {"id": "y-shaped", "label": "Y-shaped (5 nodes)"},
            {"id": "apical-bud", "label": "Apical bud (7 nodes)"},
            {"id": "growing-apex", "label": "Growing apex (2 nodes, grow mode)"}
        ],
        "feedback_types": [
            {"id": "quadratic", "label": "Quadratic (Mitchison 1980)"},
            {"id": "hill", "label": "Hill (configurable exponent)"},
            {"id": "sigmoid", "label": "Sigmoidal"},
            {"id": "piecewise", "label": "Piecewise linear"}
        ]
    }))
}

// ── Server entry point ─────────────────────────────────────────────────────

pub async fn start(config: ServerConfig) {
    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    let app = Router::new()
        .route("/api/health", get(handle_health))
        .route("/api/presets", get(handle_presets))
        .route("/api/catalog", get(handle_catalog))
        .route("/api/diagnose", post(handle_diagnose))
        .route("/api/leaf", post(handle_leaf))
        .route("/api/simulate/run", post(handle_simulate))
        .route("/api/simulate/grow", post(handle_grow))
        .layer(cors)
        .nest_service("/", ServeDir::new(&config.static_dir));

    let addr = format!("{}:{}", config.host, config.port);
    println!("  Capsicum FSPM — Web UI");
    println!("  Listening on http://{}", addr);
    println!("  Open http://{} in your browser", addr);

    let listener = match tokio::net::TcpListener::bind(&addr).await {
        Ok(l) => l,
        Err(e) => {
            eprintln!("Cannot listen on {addr}: {e}. Use --port to choose another port.");
            std::process::exit(1);
        }
    };
    axum::serve(listener, app).await.unwrap();
}
