use crate::graph::SimulationParams;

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
    Ok(())
}
