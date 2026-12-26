//! Leaves of the simulated crop as individuals: when each one appeared, how much light
//! and sap it gets, and what the phloem takes from it or brings to it.
//!
//! The totals come from the crop model (`crop.rs`) and are only divided here. The mobile
//! nutrients of all leaves together always match the crop's tissue concentration. The
//! inside of each leaf is left to `blade.rs`.

use crate::blade::{Leaf, LeafDay, YOUNG};
use crate::crop::*;

/// Leaves simulated at most. In larger canopies each stands for several leaves of the
/// same age.
pub const MAX_LEAVES: usize = 72;
/// Leaves that expand at the same time: 5 on a single stem, 30% of all once the plant
/// has branched and every branch has a growing tip
fn expanding_leaves(leaves: f64) -> f64 {
    (0.3 * leaves).max(5.0)
}
/// Number of leaves in a canopy as large as `r` full-grown leaves; expanding leaves have
/// half their size on average
fn leaves_for(r: f64) -> f64 {
    (r + 2.5).max(r / 0.85)
}
/// Sinks take this share of the arriving nutrient directly at the stem nodes (transfer
/// from xylem to phloem); the rest follows the water into the leaves in proportion to
/// their transpiration. N, P, K, Ca, Mg, Fe.
const DIRECT: [f64; 6] = [0.6, 0.6, 0.6, 0.0, 0.3, 0.8];
/// Extinction of light in the canopy
const EXTINCTION: f64 = 0.6;
/// Share of new vegetative mass that becomes leaves
const LEAF_SHARE: f64 = 0.5;
/// Fall of water potential at midday per litre transpired per m² of leaf and day (MPa):
/// from the soil to the petiole, and from the petiole to the mean mesophyll node. The
/// latter is a leaf conductance of 10 mmol/m²/s/MPa when the midday rate is 1.6 times
/// the mean of a 12-hour day.
const FALL: (f64, f64) = (0.20, 0.20);

/// Under a strong demand stomata close at noon, so the midday rate grows more slowly than
/// the daily sum (L/m²)
fn midday(daily: f64) -> f64 {
    daily / (1.0 + daily / 5.0)
}
/// Salt in the sap relative to the root solution. Roots keep out ~99%.
const LEAK: f64 = 0.01;

/// Water relations of the plant on one day
#[derive(Debug, Clone, Copy)]
struct Stream {
    potential: f64,
    loss_water: f64,
    loss_salt: f64,
    /// Salt in the sap (mmol/L)
    salt: f64,
}

/// History of one leaf
#[derive(Debug, Clone)]
pub struct LeafRecord {
    /// Day on which the leaf appeared (0 = present at the start)
    pub born: u32,
    /// Contents of the bud (mg/g)
    pub bud: [f64; 6],
    /// One entry per day from `born` on
    pub days: Vec<LeafDay>,
}

impl LeafRecord {
    /// Conditions on a day (counted from 1) on which the leaf exists
    pub fn on(&self, day: u32) -> &LeafDay {
        &self.days[(day - self.born.max(1)) as usize]
    }
}

pub struct Canopy {
    /// Oldest first
    pub leaves: Vec<LeafRecord>,
}

/// Area of a full-grown leaf (m²)
fn typical_area(kind: PepperType) -> f64 {
    match kind {
        PepperType::Bell => 0.0080,
        PepperType::AnnuumChili => 0.0045,
        PepperType::Chinense => 0.0060,
        PepperType::Baccatum => 0.0055,
        PepperType::Frutescens => 0.0030,
    }
}

/// Blade area relative to length squared
const FORM: f64 = 0.34;

impl Canopy {
    /// Divides the crop's sap and phloem streams among its leaves
    pub fn new(c: &Cultivation, days: &[Day]) -> Canopy {
        let start = days.first().map_or(0.01, |d| d.leaf_area_m2);
        let largest = days.iter().map(|d| d.leaf_area_m2).fold(start, f64::max);
        let full = typical_area(c.plant.kind).max(largest / (0.85 * MAX_LEAVES as f64));

        let mut records: Vec<LeafRecord> = vec![];
        let mut area: Vec<f64> = vec![];
        // Contents of whole leaves (mg)
        let mut pool: Vec<[f64; 6]> = vec![];
        let mut reached = 0.0f64;
        for day in days {
            reached = reached.max(day.leaf_area_m2 / full);
            let count = leaves_for(reached);
            let shape: Vec<f64> = (0..MAX_LEAVES)
                .map(|k| {
                    let x = ((count - k as f64) / expanding_leaves(count)).clamp(0.0, 1.0);
                    x * x * (3.0 - 2.0 * x)
                })
                .take_while(|&s| s > 0.02)
                .collect();
            let scale = day.leaf_area_m2 / shape.iter().sum::<f64>();
            let old = area.clone();
            area = shape.iter().map(|s| s * scale).collect();
            let first = records.is_empty();
            for a in &area[records.len()..] {
                // A new leaf starts as a bud of 2% of its size. The phloem supplies buds
                // first, but Ca and Fe are as scarce as in the youngest tissue.
                let bud = std::array::from_fn(|i| if !first && (i == CA || i == FE) { YOUNG[i].min(day.tissue[i]) } else { YOUNG[i] });
                records.push(LeafRecord { born: if first { 0 } else { day.day }, bud, days: vec![] });
                pool.push(bud.map(|x| x * a / SLA));
            }
            let mass: Vec<f64> = area.iter().map(|a| a / SLA).collect();
            let gained: Vec<f64> = (0..area.len()).map(|k| (mass[k] - old.get(k).copied().unwrap_or(area[k]) / SLA).max(0.0)).collect();
            let expanding: Vec<bool> = shape.iter().map(|&s| s < 1.0).collect();

            // Light and transpiration from the top down
            let mut above = 0.0;
            let mut pull = vec![0.0; area.len()];
            for k in (0..area.len()).rev() {
                let light = (-EXTINCTION * (above + 0.5 * area[k]) / c.plant.spacing_m2).exp();
                pull[k] = area[k] * (0.3 + 0.7 * light);
                above += area[k];
            }
            let pull_sum: f64 = pull.iter().sum();
            let stream = stream(day);

            let mut sap = vec![[0.0; 6]; area.len()];
            let mut phloem = vec![[0.0; 6]; area.len()];
            let mass_sum: f64 = mass.iter().sum();
            for i in 0..6 {
                // Lost leaf area takes its share along
                for k in 0..area.len() {
                    if let Some(&a) = old.get(k) {
                        if a > area[k] {
                            pool[k][i] *= area[k] / a;
                        }
                    }
                }
                let arriving = day.uptake_mg[i] * (1.0 - DIRECT[i]) * if i == FE { LEAF_SHARE } else { 1.0 };
                for k in 0..area.len() {
                    sap[k][i] = arriving * pull[k] / pull_sum;
                }
                if i == CA {
                    // moves with water only
                } else if i == FE {
                    // Hardly leaves a leaf again; most goes straight to the growing ones
                    let direct = day.uptake_mg[FE] * DIRECT[FE] * LEAF_SHARE;
                    let total: f64 = gained.iter().sum();
                    for k in 0..area.len() {
                        if total > 0.0 {
                            sap[k][FE] += direct * gained[k] / total;
                        }
                    }
                } else {
                    // What all leaves must hold together, less what they have and receive
                    let needed = day.tissue[i] * mass_sum - pool.iter().map(|p| p[i]).sum::<f64>() - arriving;
                    let demand: Vec<f64> = (0..area.len()).map(|k| (TARGET[i] * gained[k] - if expanding[k] { sap[k][i] } else { 0.0 }).max(0.0)).collect();
                    let wanted: f64 = demand.iter().sum();
                    // Grown leaves offer what exceeds the content of senescent tissue
                    let offer: Vec<f64> = (0..area.len())
                        .map(|k| if expanding[k] { 0.0 } else { (pool[k][i] + sap[k][i] - MINIMAL[i] * mass[k]).max(0.0) })
                        .collect();
                    let available: f64 = offer.iter().sum();
                    let export = (wanted - needed).clamp(0.0, 0.5 * available);
                    let import = needed + export;
                    for k in 0..area.len() {
                        if available > 0.0 {
                            phloem[k][i] -= export * offer[k] / available;
                        }
                        // Growing leaves first; a surplus or a shortage beyond that is shared
                        let covered = import.clamp(0.0, wanted);
                        if wanted > 0.0 {
                            phloem[k][i] += covered * demand[k] / wanted;
                        }
                        phloem[k][i] += (import - covered) * mass[k] / mass_sum;
                    }
                }
                for k in 0..area.len() {
                    pool[k][i] += sap[k][i] + phloem[k][i];
                }
            }

            for k in 0..area.len() {
                let water = day.transpiration_l * pull[k] / pull_sum;
                records[k].days.push(LeafDay {
                    mass: mass[k],
                    growth: old.get(k).map_or(1.0, |&a| (area[k] / a).max(1.0)),
                    expanding: expanding[k],
                    length: (area[k].min(typical_area(c.plant.kind)) / FORM).sqrt(),
                    water: water / mass[k],
                    sap: sap[k].map(|x| x / mass[k]),
                    salt: water * stream.salt / mass[k],
                    phloem: phloem[k].map(|x| x / mass[k]),
                    potential: stream.potential,
                    fall: FALL.1 * midday(water / area[k]),
                    loss_water: stream.loss_water,
                    loss_salt: stream.loss_salt,
                });
            }
        }
        Canopy { leaves: records }
    }

    /// State of every leaf at the end of the given days (counted from 1, ascending).
    /// Leaves do not influence each other here, so they are computed in parallel.
    pub fn grow(&self, at: &[u32]) -> Vec<Vec<Leaf>> {
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(8);
        let mut done: Vec<(usize, Vec<Option<Leaf>>)> = std::thread::scope(|scope| {
            let workers: Vec<_> = (0..threads)
                .map(|w| {
                    scope.spawn(move || {
                        let own = (w..self.leaves.len()).step_by(threads);
                        own.map(|k| (k, self.leaf(k, at))).collect::<Vec<_>>()
                    })
                })
                .collect();
            workers.into_iter().flat_map(|w| w.join().expect("leaf simulation does not panic")).collect()
        });
        done.sort_by_key(|(k, _)| *k);
        let mut snapshots = vec![vec![]; at.len()];
        for (_, states) in done {
            for (s, state) in snapshots.iter_mut().zip(states) {
                s.extend(state);
            }
        }
        snapshots
    }

    /// One leaf at the end of the given days, `None` before it appeared
    pub fn leaf(&self, k: usize, at: &[u32]) -> Vec<Option<Leaf>> {
        let record = &self.leaves[k];
        let first = record.born.max(1);
        let mut leaf = Leaf::new(record.bud);
        let mut next = first;
        at.iter()
            .map(|&day| {
                while next <= day && ((next - first) as usize) < record.days.len() {
                    leaf.step(record.on(next));
                    next += 1;
                }
                (day >= first).then(|| leaf.clone())
            })
            .collect()
    }
}

fn stream(day: &Day) -> Stream {
    // Retention curve: -1.5 MPa at the wilting point, -0.06 MPa with half of the water left
    let retention = |available: f64| -1.5 * (-6.4 * available.clamp(0.0, 1.0)).exp();
    let matric = retention(day.water_mean);
    let osmotic = -0.036 * day.ec;
    // Without oxygen the water channels of the roots close, so their resistance rises
    let way = FALL.0 * midday(day.transpiration_l / day.leaf_area_m2);
    let roots = way * (1.0 / day.root_factor.max(0.1) - 1.0);
    Stream {
        potential: matric + osmotic - way - roots,
        loss_water: (retention(1.0) - matric + roots).max(0.0),
        loss_salt: (-osmotic - 0.05).max(0.0),
        // ~10 mmol/L of salt per dS/m
        salt: LEAK * 10.0 * day.ec,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaves_together_hold_what_the_crop_model_says() {
        let c = Cultivation::default();
        let r = simulate(&c);
        let canopy = Canopy::new(&c, &r.days);
        for (day, leaves) in [20, 45, 75].iter().zip(canopy.grow(&[20, 45, 75])) {
            let today = &r.days[day - 1];
            let days: Vec<&LeafDay> = canopy.leaves[..leaves.len()].iter().map(|l| l.on(*day as u32)).collect();
            let mass: f64 = days.iter().map(|d| d.mass).sum();
            assert!((mass * SLA / today.leaf_area_m2 - 1.0).abs() < 1e-9);
            let water: f64 = days.iter().map(|d| d.water * d.mass).sum();
            assert!((water / today.transpiration_l - 1.0).abs() < 1e-9);
            for i in [N, P, K, MG] {
                let held = days.iter().zip(&leaves).map(|(d, l)| d.mass * l.mean(i)).sum::<f64>() / mass;
                assert!((held / today.tissue[i] - 1.0).abs() < 0.02, "day {day}, {}: {held} {}", NUTRIENTS[i], today.tissue[i]);
            }
        }
    }

    #[test]
    fn leaves_appear_in_order_and_grow_up() {
        let c = Cultivation::default();
        let canopy = Canopy::new(&c, &simulate(&c).days);
        assert!(canopy.leaves.len() <= MAX_LEAVES);
        assert!(canopy.leaves.windows(2).all(|l| l[0].born <= l[1].born));
        assert!(!canopy.leaves[0].on(c.days).expanding);
        assert!(canopy.leaves.last().unwrap().on(c.days).expanding);
    }
}
