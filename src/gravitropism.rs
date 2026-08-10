use crate::graph::PlantGraph;

/// Default gravity vector (downward along negative Z)
pub const DEFAULT_GRAVITY: [f64; 3] = [0.0, 0.0, -1.0];

/// Maximum allowable curvature (rad/mm) to prevent numerical instability
const MAX_CURVATURE: f64 = 0.5;

/// Gravity direction angle (π from vertical-up = straight down).
/// This is θ_g in the root equation: dκ/dt = −β sin(θ_tip − θ_g) − γ·κ
pub const ROOT_GRAVITY_ANGLE: f64 = std::f64::consts::PI;

/// Literature-backed root parameters (Arabidopsis, Moulia et al. 2021, n=114 roots).
pub mod root_params {
    /// Root radius (μm)
    pub const RADIUS_UM: f64 = 65.0;
    /// Growth zone length (mm)
    pub const GROWTH_ZONE_MM: f64 = 0.60;
    /// Tip growth velocity (mm/h)
    pub const GROWTH_VELOCITY_MM_PER_H: f64 = 0.13;
    /// Gravitropic sensitivity β (average of fit and bend methods)
    pub const GRAVICEPTIVE: f64 = 0.13;
    /// Proprioceptive sensitivity γ
    pub const PROPRIOCEPTIVE: f64 = 1.6;
    /// Critical damping γ_crit
    pub const CRITICAL_DAMPING: f64 = 0.9;
    /// Effective gravitational sensitivity η = β·Lgz/r
    pub const EFFECTIVE_GRAV_SENSITIVITY: f64 = 1.1;
    /// Oscillation quality factor Q
    pub const QUALITY_FACTOR: f64 = 0.44;
}

/// Default gravitropic set-point angles by branch order (radians from vertical).
/// Index 0 = main stem (straight up), index 1 = first-order branch, etc.
pub const DEFAULT_GSA_BY_ORDER: [f64; 5] = [
    0.0,                        // main stem: vertical
    50.0_f64.to_radians(),      // first-order: ~50° from vertical
    70.0_f64.to_radians(),      // second-order: ~70° from vertical
    80.0_f64.to_radians(),      // third-order: ~80° from vertical
    85.0_f64.to_radians(),      // fourth-order+: ~85° from vertical
];

/// Get the default GSA for a given branch order.
pub fn default_gsa(order: usize) -> f64 {
    DEFAULT_GSA_BY_ORDER.get(order).copied().unwrap_or_else(|| 85.0_f64.to_radians())
}

/// Compute per-edge gravitropic modulation factors for PIN polarization.
///
/// Each edge's direction is compared to the gravity vector.
/// Edges aligned with gravity (pointing downward) get enhanced transporter
/// reinforcement; edges against gravity get suppressed.
///
/// Note: this modulates auxin transport channelization, NOT bending.
/// Bending is handled by the curvature-based model (update_curvature / apply_curvature).
///
/// Returns a vector of modulation factors `m_ij` in [0, 2] indexed by EdgeIndex.
pub fn compute_gravitropic_factors(
    graph: &PlantGraph,
    gravity: &[f64; 3],
    sensitivity: f64,
) -> Vec<f64> {
    let n_edges = graph.edge_count();
    let mut factors = vec![1.0; n_edges];
    if sensitivity <= 0.0 {
        return factors;
    }

    for edge_idx in graph.graph.edge_indices() {
        let (src, tgt) = graph.graph.edge_endpoints(edge_idx).unwrap();
        let src_pos = graph.graph[src].position;
        let tgt_pos = graph.graph[tgt].position;

        let dir = [
            tgt_pos[0] - src_pos[0],
            tgt_pos[1] - src_pos[1],
            tgt_pos[2] - src_pos[2],
        ];
        let dir_len = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2])
            .sqrt()
            .max(0.001);

        let cos_theta = (dir[0] * gravity[0] + dir[1] * gravity[1] + dir[2] * gravity[2]) / dir_len;
        let modulation = 1.0 + sensitivity * cos_theta;
        factors[edge_idx.index()] = modulation.clamp(0.0, 2.0);
    }

    factors
}

/// Update curvature using the gravitropism-proprioception model with set-point angle.
///
/// dκ/dt = β·sin(θ − θ_target) − γ·κ
///
/// Moulia et al. notation:
/// - κ = curvature (rad/mm), positive = bending toward set-point
/// - θ = current angle from vertical (0 = straight up, π/2 = horizontal)
/// - θ_target = gravitropic set-point angle (target angle from vertical)
/// - β = graviceptive sensitivity (how strongly gravity drives bending)
/// - γ = proprioceptive sensitivity (how strongly the organ resists further bending)
/// - dt = time step in seconds
/// - in_zone = whether this node is still in its elongation zone (can sense gravity)
///
/// The model naturally produces:
/// - Gradual bending (no snapping)
/// - No overshoot (proportional damping grows with curvature)
/// - Smooth settling at the set-point angle (not necessarily vertical)
/// - Correction back to GSA if displaced (e.g., by wind or weight)
///
/// Stability requires γ > 1 (ACĖ model hard floor).
/// Uses semi-implicit Euler integration (implicit in damping) for unconditional stability.
pub fn update_curvature(
    curvature: f64,
    growth_dir: &[f64; 3],
    set_point: f64,
    graviceptive: f64,
    proprioceptive: f64,
    dt: f64,
    in_zone: bool,
) -> f64 {
    if graviceptive <= 0.0 && proprioceptive <= 0.0 {
        return curvature;
    }

    let dir_len = (growth_dir[0].powi(2) + growth_dir[1].powi(2) + growth_dir[2].powi(2))
        .sqrt()
        .max(0.001);
    let nd = [growth_dir[0] / dir_len, growth_dir[1] / dir_len, growth_dir[2] / dir_len];

    // cos(angle from vertical) = nd · UP
    let cos_theta = nd[2].clamp(-1.0, 1.0);
    let theta = cos_theta.acos();

    // Deviation from set-point: positive if above target (more vertical), negative if below
    let deviation = theta - set_point;

    // Semi-implicit Euler: implicit in damping term for unconditional stability.
    // dκ/dt = β·sin(θ − θ_target) − γ·κ
    // κ_new = (κ + β·sin(deviation)·dt) / (1 + γ·dt)
    // This avoids oscillation/instability when γ·dt > 2.
    let new_curvature = if !in_zone {
        // Outside elongation zone: curvature is "locked in" — no further change
        curvature
    } else if graviceptive > 0.0 {
        // Full gravitropism-proprioception dynamics
        (curvature + graviceptive * deviation.sin() * dt) / (1.0 + proprioceptive * dt)
    } else {
        // In zone but no gravity drive: proprioceptive straightening only
        curvature / (1.0 + proprioceptive * dt)
    };

    new_curvature.clamp(-MAX_CURVATURE, MAX_CURVATURE)
}

/// Compute the angle of a direction vector relative to vertical (up).
/// Returns angle in [0, π]: 0 = straight up, π/2 = horizontal, π = straight down.
pub fn angle_from_vertical(dir: &[f64; 3]) -> f64 {
    let len = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2])
        .sqrt()
        .max(0.001);
    let cos_theta = (dir[2] / len).clamp(-1.0, 1.0);
    cos_theta.acos()
}

/// Update curvature for a root node using the apical-sensing AC model.
///
/// dκ/dt = −β sin(θ_tip − θ_g) − γ·κ
///
/// Architectural differences from the shoot model:
/// - θ_tip is the TIP's angle to gravity (apical sensing only), not per-node local angle
/// - Sign on graviceptive term is flipped (root steers TOWARD gravity, shoots steer toward GSA)
/// - Outside the elongation zone: HARD FREEZE — curvature never updates again (mature zone is frozen)
///
/// Parameters:
/// - tip_angle: angle of the root tip from vertical (radians), computed once at the apex
/// - graviceptive: β, gravitropic sensitivity
/// - proprioceptive: γ, proprioceptive sensitivity (curvature self-damping)
/// - dt: time step in seconds
/// - in_zone: whether this node is still in the elongation zone
pub fn update_root_curvature(
    curvature: f64,
    tip_angle: f64,
    graviceptive: f64,
    proprioceptive: f64,
    dt: f64,
    in_zone: bool,
) -> f64 {
    // Hard freeze: once a node exits the elongation zone, its curvature is permanently locked.
    // The mature zone never updates again — this is not an approximation, it's the model.
    if !in_zone {
        return curvature;
    }

    // Deviation of tip from gravity direction (θ_g = π = straight down)
    let deviation = tip_angle - ROOT_GRAVITY_ANGLE;

    // Semi-implicit Euler: implicit in damping for unconditional stability.
    // dκ/dt = −β sin(θ_tip − θ_g) − γ·κ
    // κ_new = (κ − β·sin(deviation)·dt) / (1 + γ·dt)
    let new_curvature = if graviceptive > 0.0 {
        (curvature - graviceptive * deviation.sin() * dt) / (1.0 + proprioceptive * dt)
    } else {
        // No gravity drive: proprioceptive straightening only
        curvature / (1.0 + proprioceptive * dt)
    };

    new_curvature.clamp(-MAX_CURVATURE, MAX_CURVATURE)
}

/// Apply accumulated curvature to compute a new growth direction.
///
/// Rotates the growth direction toward the set-point direction by angle = curvature * length.
/// The rotation axis is perpendicular to both the current direction and set-point direction.
/// Positive curvature rotates toward the set-point; negative rotates away.
pub fn apply_curvature(
    growth_dir: &[f64; 3],
    curvature: f64,
    length: f64,
    set_point_dir: &[f64; 3],
) -> [f64; 3] {
    let angle = curvature * length;

    let dir_len = (growth_dir[0].powi(2) + growth_dir[1].powi(2) + growth_dir[2].powi(2))
        .sqrt()
        .max(0.001);
    let nd = [growth_dir[0] / dir_len, growth_dir[1] / dir_len, growth_dir[2] / dir_len];

    let tp_len = (set_point_dir[0].powi(2) + set_point_dir[1].powi(2) + set_point_dir[2].powi(2))
        .sqrt()
        .max(0.001);
    let td = [set_point_dir[0] / tp_len, set_point_dir[1] / tp_len, set_point_dir[2] / tp_len];

    if angle.abs() < 1e-9 {
        return [nd[0], nd[1], nd[2]];
    }

    // Rotation axis: perpendicular to both current direction and set-point direction
    let axis = [
        nd[1] * td[2] - nd[2] * td[1],
        nd[2] * td[0] - nd[0] * td[2],
        nd[0] * td[1] - nd[1] * td[0],
    ];
    let axis_len = (axis[0].powi(2) + axis[1].powi(2) + axis[2].powi(2)).sqrt();

    if axis_len < 1e-9 {
        return [nd[0], nd[1], nd[2]];
    }

    let axis = [axis[0] / axis_len, axis[1] / axis_len, axis[2] / axis_len];

    // Rodrigues' rotation formula
    let cos_a = angle.cos();
    let sin_a = angle.sin();
    let dot = nd[0] * axis[0] + nd[1] * axis[1] + nd[2] * axis[2];
    let cross = [
        axis[1] * nd[2] - axis[2] * nd[1],
        axis[2] * nd[0] - axis[0] * nd[2],
        axis[0] * nd[1] - axis[1] * nd[0],
    ];

    let new_dir = [
        nd[0] * cos_a + cross[0] * sin_a + axis[0] * dot * (1.0 - cos_a),
        nd[1] * cos_a + cross[1] * sin_a + axis[1] * dot * (1.0 - cos_a),
        nd[2] * cos_a + cross[2] * sin_a + axis[2] * dot * (1.0 - cos_a),
    ];

    let new_len = (new_dir[0].powi(2) + new_dir[1].powi(2) + new_dir[2].powi(2))
        .sqrt()
        .max(0.001);
    [new_dir[0] / new_len, new_dir[1] / new_len, new_dir[2] / new_len]
}

/// Compute steady-state curvature for a given deviation from set-point.
/// At steady state: κ = (β/γ)·sin(θ − θ_target)
pub fn steady_state_curvature(deviation: f64, graviceptive: f64, proprioceptive: f64) -> f64 {
    if proprioceptive <= 0.0 {
        return 0.0;
    }
    (graviceptive / proprioceptive * deviation.sin()).clamp(-MAX_CURVATURE, MAX_CURVATURE)
}

/// Compute the dimensionless B number: B = β·Lgz/γ.
/// Literature values: 2–5 for most species, range 0–10.
pub fn b_number(graviceptive: f64, elongation_zone_length_mm: f64, proprioceptive: f64) -> f64 {
    if proprioceptive <= 0.0 {
        return f64::INFINITY;
    }
    graviceptive * elongation_zone_length_mm / proprioceptive
}

/// Approximate convergence time: Tc ≈ 1/γ (seconds).
pub fn convergence_time(proprioceptive: f64) -> f64 {
    if proprioceptive <= 0.0 {
        return f64::INFINITY;
    }
    1.0 / proprioceptive
}

/// Check the ACĖ stability condition: γ > 1 (proprioceptive must exceed 1).
pub fn is_stable(proprioceptive: f64) -> bool {
    proprioceptive > 1.0
}

/// Check fixed-curvature avoidance: convergence must happen before material exits elongation zone.
/// Returns true if Tc < Lgz/v (where v is growth speed = extension_length / growth_interval).
pub fn avoids_fixed_curvature(
    _graviceptive: f64,
    proprioceptive: f64,
    elongation_zone_length_mm: f64,
    growth_speed_mm_per_s: f64,
) -> bool {
    if proprioceptive <= 0.0 || growth_speed_mm_per_s <= 0.0 {
        return false;
    }
    let tc = 1.0 / proprioceptive;
    let residence_time = elongation_zone_length_mm / growth_speed_mm_per_s;
    tc < residence_time
}

/// Compute the target direction vector for a given set-point angle and azimuth.
/// Azimuth determines the compass direction of the set-point (0 = +X, π/2 = +Y).
pub fn set_point_direction(set_point: f64, azimuth: f64) -> [f64; 3] {
    let sp = set_point.sin();
    let cp = set_point.cos();
    [sp * azimuth.cos(), sp * azimuth.sin(), cp]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::{PlantGraph, SimulationParams, TissueNode, TissueType, TransportEdge};

    fn make_test_graph() -> PlantGraph {
        let mut graph = PlantGraph::new(SimulationParams::default_canalization());
        let n0 = graph.add_node(TissueNode::new("top", TissueType::Internode, [0.0, 0.0, 2.0]));
        let n1 = graph.add_node(TissueNode::new("bot", TissueType::Internode, [0.0, 0.0, 0.0]));
        let n2 = graph.add_node(TissueNode::new("side", TissueType::Internode, [2.0, 0.0, 2.0]));
        graph.add_edge(n0, n1, TransportEdge::new(2.0));
        graph.add_edge(n1, n0, TransportEdge::new(2.0));
        graph.add_edge(n0, n2, TransportEdge::new(2.0));
        graph
    }

    #[test]
    fn test_gravitropic_factors_zero_sensitivity() {
        let graph = make_test_graph();
        let factors = compute_gravitropic_factors(&graph, &DEFAULT_GRAVITY, 0.0);
        for f in &factors {
            assert!((*f - 1.0).abs() < 1e-10, "Expected 1.0 at zero sensitivity");
        }
    }

    #[test]
    fn test_gravitropic_factors_downward_boosted() {
        let graph = make_test_graph();
        let factors = compute_gravitropic_factors(&graph, &DEFAULT_GRAVITY, 0.5);
        assert!((factors[0] - 1.5).abs() < 0.01,
            "Downward edge should be boosted, got {}", factors[0]);
        assert!((factors[1] - 0.5).abs() < 0.01,
            "Upward edge should be suppressed, got {}", factors[1]);
        assert!((factors[2] - 1.0).abs() < 0.01,
            "Horizontal edge should be unchanged, got {}", factors[2]);
    }

    #[test]
    fn test_gsa_by_order() {
        assert!((default_gsa(0) - 0.0).abs() < 1e-9, "Main stem GSA should be 0");
        assert!(default_gsa(1) > 0.0, "First-order branch GSA should be > 0");
        assert!(default_gsa(1) < default_gsa(2), "Higher order branches should have larger GSA");
    }

    #[test]
    fn test_curvature_horizontal_shoot_with_gsa() {
        // A horizontal shoot (θ=90°) with GSA=0 (vertical target) should develop curvature
        let dir = [1.0, 0.0, 0.0];
        let kappa = update_curvature(0.0, &dir, 0.0, 0.1, 0.5, 1.0, true);
        assert!(kappa > 0.0, "Horizontal shoot with vertical target should develop curvature");
    }

    #[test]
    fn test_curvature_at_set_point_no_change() {
        // A shoot at its set-point angle should not develop curvature
        let gsa = 50.0_f64.to_radians();
        let dir = [gsa.sin(), 0.0, gsa.cos()];  // direction at the set-point angle
        let kappa = update_curvature(0.0, &dir, gsa, 0.1, 0.5, 1.0, true);
        assert!(kappa.abs() < 1e-9,
            "Shoot at set-point should have zero curvature, got {}", kappa);
    }

    #[test]
    fn test_curvature_correction_back_to_gsa() {
        // A branch displaced from its GSA should develop curvature to correct back
        let gsa = 50.0_f64.to_radians();
        // Branch is more vertical than its GSA (deviation = -20°)
        let dir = [(gsa - 0.35).sin(), 0.0, (gsa - 0.35).cos()];
        let kappa = update_curvature(0.0, &dir, gsa, 0.1, 0.5, 1.0, true);
        assert!(kappa < 0.0,
            "Branch more vertical than GSA should develop negative curvature (bend outward), got {}", kappa);
    }

    #[test]
    fn test_curvature_no_sensing_outside_zone() {
        // Outside elongation zone: curvature should be "locked in" — no change
        let dir = [1.0, 0.0, 0.0];
        let initial_kappa = 0.1;
        let kappa = update_curvature(initial_kappa, &dir, 0.0, 3.0, 3.0, 1.0, false);
        assert!((kappa - initial_kappa).abs() < 1e-9,
            "Outside zone: curvature should be locked, got {} vs {}", kappa, initial_kappa);
    }

    #[test]
    fn test_curvature_proprioceptive_only_in_zone() {
        // In zone but no graviceptive drive: curvature should decay (straighten)
        let dir = [1.0, 0.0, 0.0];
        let initial_kappa = 0.2;
        let kappa = update_curvature(initial_kappa, &dir, 0.0, 0.0, 3.0, 1.0, true);
        assert!(kappa.abs() < initial_kappa.abs(),
            "No drive in zone: curvature should decay (straighten), got {} vs {}", kappa, initial_kappa);
    }

    #[test]
    fn test_curvature_provinces_steady_state_with_gsa() {
        // After many steps, curvature should converge to steady state
        let gsa = 50.0_f64.to_radians();
        let dir = [1.0, 0.0, 0.0];  // horizontal, well above GSA
        let alpha = 0.1;
        let beta = 0.5;
        let dt = 1.0;
        let mut kappa = 0.0;

        for _ in 0..1000 {
            kappa = update_curvature(kappa, &dir, gsa, alpha, beta, dt, true);
        }

        let deviation = std::f64::consts::FRAC_PI_2 - gsa;
        let expected_ss = steady_state_curvature(deviation, alpha, beta);
        assert!((kappa - expected_ss).abs() < 1e-6,
            "Should converge to steady state {}, got {}", expected_ss, kappa);
    }

    #[test]
    fn test_apply_curvature_bends_toward_set_point() {
        // GSA=0 (vertical target), positive curvature should bend upward
        let dir = [1.0, 0.0, 0.0];
        let set_point = [0.0, 0.0, 1.0];  // GSA=0 → straight up
        let new_dir = apply_curvature(&dir, 0.2, 1.0, &set_point);
        assert!(new_dir[2] > 0.0,
            "Positive curvature should bend toward set-point, got z={}", new_dir[2]);
    }

    #[test]
    fn test_apply_curvature_bends_away_with_negative() {
        // Negative curvature should bend away from set-point
        let dir = [0.3, 0.0, 0.95];  // nearly vertical
        let set_point = [0.0, 0.0, 1.0];  // GSA=0
        let new_dir = apply_curvature(&dir, -0.2, 1.0, &set_point);
        // Should become more horizontal (z should decrease)
        assert!(new_dir[2] < dir[2],
            "Negative curvature should bend away from set-point");
    }

    #[test]
    fn test_apply_curvature_no_change_when_zero() {
        let dir = [1.0, 0.0, 0.0];
        let set_point = [0.0, 0.0, 1.0];
        let new_dir = apply_curvature(&dir, 0.0, 1.0, &set_point);
        assert!((new_dir[0] - 1.0).abs() < 1e-9);
        assert!(new_dir[1].abs() < 1e-9);
        assert!(new_dir[2].abs() < 1e-9);
    }

    #[test]
    fn test_no_overshoot_with_gsa() {
        // A near-vertical shoot with GSA=0 should not overshoot
        let graviceptive = 3.0;
        let proprioceptive = 3.0;
        let dt = 1.0;

        let mut dir: [f64; 3] = [0.1, 0.0, 0.995];
        let len = (dir[0].powi(2) + dir[2].powi(2)).sqrt();
        dir = [dir[0] / len, 0.0, dir[2] / len];
        let mut kappa = 0.0;
        let set_point = [0.0, 0.0, 1.0];  // GSA=0

        for _ in 0..100 {
            kappa = update_curvature(kappa, &dir, 0.0, graviceptive, proprioceptive, dt, true);
            dir = apply_curvature(&dir, kappa, 1.0, &set_point);
        }

        assert!(dir[2] > 0.0,
            "Near-vertical shoot should stay upward, got z={}", dir[2]);
    }

    #[test]
    fn test_gradual_bending_with_gsa() {
        // Simulate a horizontal branch with GSA=50° bending toward its set-point
        let gsa = 50.0_f64.to_radians();
        let graviceptive = 3.0;
        let proprioceptive = 3.0;
        let dt = 1.0;
        let length = 1.0;

        let mut dir = [1.0, 0.0, 0.0];  // horizontal
        let mut kappa = 0.0;
        let set_point = set_point_direction(gsa, 0.0);  // GSA=50°, azimuth=0

        for _ in 0..100 {
            kappa = update_curvature(kappa, &dir, gsa, graviceptive, proprioceptive, dt, true);
            dir = apply_curvature(&dir, kappa, length, &set_point);
        }

        // After settling, the angle from vertical should be close to GSA
        let final_angle = dir[2].clamp(-1.0, 1.0).acos();
        assert!(
            (final_angle - gsa).abs() < 0.15,
            "Should settle near GSA {:.2} rad, got {:.2} rad",
            gsa, final_angle
        );
    }

    #[test]
    fn test_set_point_direction() {
        let dir = set_point_direction(0.0, 0.0);
        assert!((dir[2] - 1.0).abs() < 1e-9, "GSA=0 should point straight up");

        let dir_90 = set_point_direction(std::f64::consts::FRAC_PI_2, 0.0);
        assert!((dir_90[0] - 1.0).abs() < 1e-9, "GSA=90° azimuth=0 should point along +X");
        assert!(dir_90[2].abs() < 1e-9, "GSA=90° should be horizontal");
    }

    // =========================================================================
    // ROOT GRAVITROPISM TESTS (apical-sensing AC model)
    // =========================================================================

    #[test]
    fn test_root_curvature_horizontal_tip_bends_down() {
        // A horizontal root tip (θ_tip = π/2) should develop positive curvature,
        // which bends the growth direction toward gravity (downward).
        let tip_angle = std::f64::consts::FRAC_PI_2;
        let kappa = update_root_curvature(0.0, tip_angle, 0.13, 1.6, 1.0, true);
        assert!(kappa > 0.0,
            "Horizontal root tip should develop positive curvature (bend down), got {}", kappa);
    }

    #[test]
    fn test_root_curvature_at_gravity_no_change() {
        // A root tip pointing straight down (θ_tip = π = θ_g) should have zero driving force.
        let tip_angle = std::f64::consts::PI;
        let kappa = update_root_curvature(0.0, tip_angle, 0.13, 1.6, 1.0, true);
        assert!(kappa.abs() < 1e-9,
            "Root at gravity angle should have zero curvature, got {}", kappa);
    }

    #[test]
    fn test_root_curvature_hard_freeze_outside_zone() {
        // Outside elongation zone: curvature must be hard-frozen (no change, no decay).
        let initial_kappa = 0.15;
        let kappa = update_root_curvature(initial_kappa, std::f64::consts::FRAC_PI_2, 0.13, 1.6, 1.0, false);
        assert!((kappa - initial_kappa).abs() < 1e-9,
            "Outside zone: curvature must be hard-frozen, got {} vs {}", kappa, initial_kappa);
    }

    #[test]
    fn test_root_curvature_correction_back_to_gravity() {
        // A root tip displaced upward from gravity (θ_tip < π) should develop curvature to correct back.
        // θ_tip = 2π/3 (120° from vertical), θ_g = π (180°), deviation = -π/3
        // dκ/dt = -β·sin(-π/3) - γ·κ = β·sin(π/3) > 0 → positive curvature → bends down
        let tip_angle = 2.0 * std::f64::consts::PI / 3.0;
        let kappa = update_root_curvature(0.0, tip_angle, 0.13, 1.6, 1.0, true);
        assert!(kappa > 0.0,
            "Root displaced upward should develop positive curvature (correct down), got {}", kappa);
    }

    #[test]
    fn test_root_curvature_uses_tip_angle_not_local() {
        // The root model takes tip_angle as a parameter — it should NOT depend on
        // any local growth_dir (unlike the shoot model which computes θ from growth_dir).
        // Verify: same tip_angle + same initial κ always gives same result,
        // regardless of what "local angle" that κ might have been generated from.
        let tip_angle = std::f64::consts::FRAC_PI_2;
        let kappa_a = update_root_curvature(0.05, tip_angle, 0.13, 1.6, 1.0, true);
        let kappa_b = update_root_curvature(0.05, tip_angle, 0.13, 1.6, 1.0, true);
        assert!((kappa_a - kappa_b).abs() < 1e-12,
            "Same tip_angle and same κ should give identical result, got {} vs {}", kappa_a, kappa_b);

        // Different tip_angle should give different result even with same initial κ
        let kappa_down = update_root_curvature(0.05, std::f64::consts::PI, 0.13, 1.6, 1.0, true);
        assert!((kappa_a - kappa_down).abs() > 1e-6,
            "Different tip_angle should give different curvature");
    }

    #[test]
    fn test_root_curvature_converges_to_down() {
        // Simulate a horizontal root over many steps — it should bend toward straight down.
        let graviceptive = root_params::GRAVICEPTIVE;
        let proprioceptive = root_params::PROPRIOCEPTIVE;
        let dt = 1.0;
        let length = 0.1; // small steps for smooth bending

        let mut dir = [1.0, 0.0, 0.0];  // horizontal
        let mut kappa = 0.0;

        for _ in 0..2000 {
            let tip_angle = angle_from_vertical(&dir);
            kappa = update_root_curvature(kappa, tip_angle, graviceptive, proprioceptive, dt, true);
            dir = apply_curvature(&dir, kappa, length, &[0.0, 0.0, -1.0]);
        }

        // After settling, the root should point downward (z < 0)
        assert!(dir[2] < -0.5,
            "Root should converge to downward growth, got z={}", dir[2]);
    }

    #[test]
    fn test_angle_from_vertical() {
        let up = [0.0, 0.0, 1.0];
        assert!((angle_from_vertical(&up) - 0.0).abs() < 1e-9, "Straight up = 0");

        let down = [0.0, 0.0, -1.0];
        assert!((angle_from_vertical(&down) - std::f64::consts::PI).abs() < 1e-9, "Straight down = π");

        let horizontal = [1.0, 0.0, 0.0];
        assert!((angle_from_vertical(&horizontal) - std::f64::consts::FRAC_PI_2).abs() < 1e-9, "Horizontal = π/2");
    }

    #[test]
    fn test_root_params_reasonable() {
        // γ ≫ β is the headline finding: proprioception dominates
        assert!(root_params::PROPRIOCEPTIVE > root_params::GRAVICEPTIVE,
            "γ should be much larger than β");
        // γ ≈ γ_crit (near-critical damping)
        let gamma = root_params::PROPRIOCEPTIVE;
        let gamma_crit = root_params::CRITICAL_DAMPING;
        assert!((gamma - gamma_crit).abs() < 1.0,
            "γ ({}) should be near γ_crit ({})", gamma, gamma_crit);
    }
}
