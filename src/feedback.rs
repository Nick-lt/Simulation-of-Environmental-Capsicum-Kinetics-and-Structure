/// =============================================================================
/// NONLINEAR FEEDBACK FUNCTIONS (canalization hypothesis)
/// =============================================================================
/// 
/// The feedback function g(f_ij) determines how transporter polarization
/// responds to auxin flux. Nonlinearity with activation threshold is critical
/// for canalization: weak fluxes don't reinforce, strong fluxes create
/// positive feedback loops that form discrete channels.

/// Nonlinear feedback with activation threshold: Hill-like function.
/// g(f) = f^n / (k^n + |f|^n)
/// 
/// Properties:
/// - g(0) = 0 (no flux → no polarization)
/// - g(f) → 1 as |f| → ∞ (saturation)
/// - Threshold at |f| ≈ k, steepness controlled by n
/// 
/// Parameters:
/// - flux: auxin flux f_ij through the edge
/// - k: threshold parameter (must be > 0)
/// - n: Hill coefficient (steepness), default 2
pub fn hill_feedback(flux: f64, k: f64, n: f64) -> f64 {
    if k <= 0.0 {
        panic!("hill_feedback: threshold k must be positive, got {}", k);
    }
    if n <= 0.0 {
        panic!("hill_feedback: Hill coefficient n must be positive, got {}", n);
    }
    let abs_f = flux.abs();
    let kn = k.powf(n);
    let fn_ = abs_f.powf(n);
    fn_ / (kn + fn_)
}

/// Quadratic feedback (n=2 Hill): g(f) = f^2 / (k^2 + f^2)
/// This is the classical Mitchison (1980) / Rolland-Lagan formulation.
pub fn quadratic_feedback(flux: f64, k: f64) -> f64 {
    hill_feedback(flux, k, 2.0)
}

/// Sharp threshold feedback (sigmoid approximation)
/// s(f) = 0.5 * (1 + tanh((|f| - k) / w)),  g(f) = (s(f) - s(0)) / (1 - s(0))
///
/// The rescaling guarantees g(0) = 0: without flux there is no polarization,
/// also for a wide transition zone.
/// Parameters:
/// - flux: auxin flux
/// - k: center of transition (threshold)
/// - w: width of transition zone (smaller = sharper)
pub fn sigmoid_feedback(flux: f64, k: f64, w: f64) -> f64 {
    if w <= 0.0 {
        panic!("sigmoid_feedback: width w must be positive, got {}", w);
    }
    let s = |f: f64| 0.5 * (1.0 + ((f - k) / w).tanh());
    let s0 = s(0.0);
    (s(flux.abs()) - s0) / (1.0 - s0)
}

/// Piecewise linear feedback with dead zone
/// g(f) = 0                    if |f| < k_low
/// g(f) = (|f| - k_low)/(k_high - k_low)  if k_low <= |f| <= k_high
/// g(f) = 1                    if |f| > k_high
pub fn piecewise_linear_feedback(flux: f64, k_low: f64, k_high: f64) -> f64 {
    if k_low >= k_high {
        panic!(
            "piecewise_linear_feedback: k_low ({}) must be < k_high ({})",
            k_low, k_high
        );
    }
    let abs_f = flux.abs();
    if abs_f < k_low {
        0.0
    } else if abs_f > k_high {
        1.0
    } else {
        (abs_f - k_low) / (k_high - k_low)
    }
}

/// Enum to select feedback function at runtime
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FeedbackFunction {
    /// Hill function with configurable exponent
    Hill { k: f64, n: f64 },
    /// Classical quadratic (Hill n=2)
    Quadratic { k: f64 },
    /// Sigmoid with configurable width
    Sigmoid { k: f64, w: f64 },
    /// Piecewise linear with dead zone
    PiecewiseLinear { k_low: f64, k_high: f64 },
}

impl FeedbackFunction {
    /// Evaluate the feedback function for a given flux
    pub fn eval(&self, flux: f64) -> f64 {
        match *self {
            FeedbackFunction::Hill { k, n } => hill_feedback(flux, k, n),
            FeedbackFunction::Quadratic { k } => quadratic_feedback(flux, k),
            FeedbackFunction::Sigmoid { k, w } => sigmoid_feedback(flux, k, w),
            FeedbackFunction::PiecewiseLinear { k_low, k_high } => {
                piecewise_linear_feedback(flux, k_low, k_high)
            }
        }
    }

    /// String identifier for serialization
    pub fn name(&self) -> &'static str {
        match self {
            FeedbackFunction::Hill { .. } => "hill",
            FeedbackFunction::Quadratic { .. } => "quadratic",
            FeedbackFunction::Sigmoid { .. } => "sigmoid",
            FeedbackFunction::PiecewiseLinear { .. } => "piecewise_linear",
        }
    }
}

impl Default for FeedbackFunction {
    fn default() -> Self {
        // Default to quadratic (Mitchison 1980) - most biologically validated
        FeedbackFunction::Quadratic { k: 0.3 }
    }
}

// =============================================================================
// UNIT TESTS
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_hill_feedback_properties() {
        let k = 1.0;
        let n = 2.0;
        // g(0) = 0
        assert!((hill_feedback(0.0, k, n) - 0.0).abs() < 1e-10);
        // g(k) = 0.5
        assert!((hill_feedback(k, k, n) - 0.5).abs() < 1e-10);
        // g(very large) ≈ 1
        assert!((hill_feedback(100.0, k, n) - 1.0).abs() < 1e-3);
        // Symmetry: g(-f) = g(f)
        assert!((hill_feedback(-2.0, k, n) - hill_feedback(2.0, k, n)).abs() < 1e-10);
    }

    #[test]
    fn test_quadratic_feedback_matches_hill_n2() {
        let k = 0.5;
        let fluxes = vec![0.0, 0.1, 0.5, 1.0, 2.0];
        for f in fluxes {
            assert!(
                (quadratic_feedback(f, k) - hill_feedback(f, k, 2.0)).abs() < 1e-12,
                "Mismatch at f={}",
                f
            );
        }
    }

    #[test]
    fn test_sigmoid_properties() {
        let k = 1.0;
        let w = 0.1;
        // g(0) ≈ 0 (below threshold)
        assert!(sigmoid_feedback(0.0, k, w) < 0.01);
        // g(k) = 0.5
        assert!((sigmoid_feedback(k, k, w) - 0.5).abs() < 1e-6);
        // g(large) ≈ 1
        assert!(sigmoid_feedback(10.0, k, w) > 0.99);
    }

    #[test]
    fn test_piecewise_dead_zone() {
        let k_low = 0.5;
        let k_high = 1.5;
        // Below dead zone: g = 0
        assert!((piecewise_linear_feedback(0.3, k_low, k_high) - 0.0).abs() < 1e-10);
        // At threshold: g = 0
        assert!((piecewise_linear_feedback(k_low, k_low, k_high) - 0.0).abs() < 1e-10);
        // At saturation: g = 1
        assert!((piecewise_linear_feedback(k_high, k_low, k_high) - 1.0).abs() < 1e-10);
        // Above saturation: g = 1
        assert!((piecewise_linear_feedback(2.0, k_low, k_high) - 1.0).abs() < 1e-10);
    }

    #[test]
    fn test_feedback_enum_dispatch() {
        let fb = FeedbackFunction::Quadratic { k: 1.0 };
        assert!((fb.eval(0.0) - 0.0).abs() < 1e-10);
        assert!((fb.eval(1.0) - 0.5).abs() < 1e-10);
        assert_eq!(fb.name(), "quadratic");
    }
}
