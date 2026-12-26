use crate::feedback::FeedbackFunction;
use crate::graph::SimulationParams;
use crate::growth::GrowthConfig;

const MAX_STEPS: f64 = 200_000.0;

pub fn validate_sim_params(p: &SimulationParams) -> Result<(), String> {
    if !p.dt.is_finite() || p.dt <= 0.0 {
        return Err("dt must be finite and > 0".into());
    }
    if !p.total_time.is_finite() || p.total_time <= 0.0 {
        return Err("total_time must be finite and > 0".into());
    }
    let n_steps = (p.total_time / p.dt).ceil();
    if n_steps > MAX_STEPS {
        return Err(format!(
            "Too many steps ({n_steps:.0}, limit {MAX_STEPS:.0}) — increase dt or decrease total_time"
        ));
    }
    if !p.alpha.is_finite() || p.alpha < 0.0 {
        return Err("alpha must be >= 0".into());
    }
    if !p.beta.is_finite() || p.beta < 0.0 {
        return Err("beta must be >= 0".into());
    }
    if !p.feedback_k.is_finite() || p.feedback_k <= 0.0 {
        return Err("feedback_k must be finite and > 0".into());
    }
    // Explicit integration is stable only if one step cannot empty a node: T is at
    // most ~α/β (capped at 10) on each of a handful of links.
    let fastest = 8.0 * (p.alpha / p.beta.max(1e-9)).min(10.0) + 5.0;
    if p.dt * fastest > 2.5 {
        return Err(format!("dt = {} is too large for a stable solution, use at most {:.3}", p.dt, 2.5 / fastest));
    }
    Ok(())
}

pub fn validate_feedback(f: &FeedbackFunction) -> Result<(), String> {
    let positive = |name: &str, v: f64| {
        if v.is_finite() && v > 0.0 { Ok(()) } else { Err(format!("{name} must be finite and > 0")) }
    };
    match *f {
        FeedbackFunction::Hill { k, n } => positive("feedback_k", k).and(positive("hill_n", n)),
        FeedbackFunction::Quadratic { k } => positive("feedback_k", k),
        FeedbackFunction::Sigmoid { k, w } => positive("feedback_k", k).and(positive("sigmoid_w", w)),
        FeedbackFunction::PiecewiseLinear { k_low, k_high } => {
            positive("feedback_k", k_low).and(positive("feedback_k", k_high - k_low))
        }
    }
}

pub fn validate_growth(p: &SimulationParams, g: &GrowthConfig) -> Result<(), String> {
    let non_negative = [
        ("extension_length", g.extension_length),
        ("new_node_auxin_fraction", g.new_node_auxin_fraction),
        ("new_edge_strength", g.new_edge_strength),
        ("graviceptive", g.graviceptive),
        ("proprioceptive", g.proprioceptive),
        ("gravitropic_pin", g.gravitropic_pin),
        ("soil_n", g.soil.nitrogen),
        ("soil_p", g.soil.phosphorus),
        ("soil_k", g.soil.potassium),
        ("soil_ca", g.soil.calcium),
    ];
    for (name, v) in non_negative {
        if !v.is_finite() || v < 0.0 {
            return Err(format!("{name} must be finite and >= 0"));
        }
    }
    if !g.branch_angle.is_finite() {
        return Err("branch_angle must be finite".into());
    }
    if g.extension_length == 0.0 {
        return Err("extension_length must be > 0".into());
    }
    if !g.growth_interval.is_finite() || g.growth_interval < p.dt {
        return Err("growth_interval must be finite and at least dt".into());
    }
    // Every tip adds up to two organs per event; forks add two tips each.
    let events = p.total_time / g.growth_interval;
    let tips = 2.0 + g.branch_interval.map_or(0.0, |b| events / b as f64);
    let organs = 2.0 * events * tips;
    if organs * (p.total_time / p.dt) > 2e7 {
        return Err(format!(
            "The plant would grow to ~{organs:.0} organs, too many for this number of steps - \
             shorten total_time, or raise growth_interval, branch_interval or dt"
        ));
    }
    Ok(())
}
