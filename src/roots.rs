//! Root zone: the medium in layers and the root system as a branching network in it.
//!
//! Every day
//!
//! 1. water enters from above, fills one layer after the other and carries salt down;
//!    roots and evaporation take it out again, capillarity evens it out,
//! 2. oxygen diffuses down through the air-filled pores while roots and microbes use it,
//! 3. root tips grow where there is water, air and space, and turn along the wall of the pot,
//! 4. roots die where they suffocate, dry out, or are burnt by salt or acid.
//!
//! No root damage has a prescribed place: rot at the bottom, burnt roots where salt gathers
//! or a root ball that follows the wall come out of the local conditions. The crop model
//! gets back how much water and nutrients the remaining roots can take up. See
//! docs/MODEL.md.

use crate::crop::{Medium, MediumKind, StartStage};
use serde::Serialize;

/// Layers of the medium, from the surface down
pub const LAYERS: usize = 10;
/// Segments of the network at most. Each stands for itself and its unresolved fine roots.
const MAX_SEGMENTS: usize = 900;
/// Air holds 21 kPa O2 = 8.6 mol/m³
const AIR: f64 = 21.0;
const MOL_PER_KPA: f64 = 8.6 / 21.0;

/// 0 at `a`, 1 at `b`, linear between; `a` may be the larger one
fn ramp(x: f64, a: f64, b: f64) -> f64 {
    ((x - a) / (b - a)).clamp(0.0, 1.0)
}

/// Reproducible pseudo-random number in [0, 1)
fn chance(a: usize, b: usize) -> f64 {
    let mut h = (a as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (b as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    h = (h ^ (h >> 29)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    (h ^ (h >> 32)) as u32 as f64 / 4_294_967_296.0
}

// ── Container and medium ────────────────────────────────────────────────────

/// Cylinder that holds the medium (cm)
#[derive(Debug, Clone, Copy, Serialize)]
pub struct Pot {
    pub radius: f64,
    pub height: f64,
    /// Open ground: no wall
    pub open: bool,
}

impl Pot {
    fn new(volume_l: f64, open: bool) -> Pot {
        let cm3 = volume_l * 1000.0;
        // Pots are about as high as wide; in open ground most roots stay in the top 40 cm
        let height = if open { 40.0 } else { (4.0 * cm3 / std::f64::consts::PI).cbrt() };
        Pot { radius: (cm3 / std::f64::consts::PI / height).sqrt(), height, open }
    }
}

/// Water, salt and air of the medium by layer
#[derive(Debug, Clone)]
pub struct Soil {
    pub pot: Pot,
    /// Litres of medium in one layer
    volume: f64,
    porosity: f64,
    wilting: f64,
    /// Water content held after free drainage
    full: [f64; LAYERS],
    /// Retention curve (van Genuchten): residual content, scale (cm), exponent
    curve: (f64, f64, f64),
    /// Microbial use of oxygen at 20 °C (mol/m³/s)
    microbes: f64,
    drains: bool,
    /// Volumetric water content
    pub theta: [f64; LAYERS],
    /// Dissolved salt (EC × litres)
    salt: [f64; LAYERS],
    /// Oxygen in the pores (kPa)
    pub oxygen: [f64; LAYERS],
}

fn retention(suction_cm: f64, porosity: f64, (residual, scale, n): (f64, f64, f64)) -> f64 {
    if suction_cm <= 0.0 {
        return porosity;
    }
    residual + (porosity - residual) * (1.0 + (suction_cm / scale).powf(n)).powf(1.0 / n - 1.0)
}

fn mean(v: &[f64; LAYERS]) -> f64 {
    v.iter().sum::<f64>() / LAYERS as f64
}

impl Soil {
    pub fn new(m: &Medium) -> Soil {
        let p = m.kind.props();
        let pot = Pot::new(m.volume_l, m.in_ground);
        // Mineral soils: class means of Carsel & Parrish. Potting media: scale fitted so
        // that a column of 20 cm holds the container capacity in `MediumProps`.
        let curve = match m.kind {
            MediumKind::Sand => (0.045, 6.9, 2.68),
            MediumKind::Loam => (0.078, 27.8, 1.56),
            MediumKind::Clay => (0.095, 52.6, 1.31),
            _ => {
                let (residual, n) = (0.6 * p.wilting, if m.kind == MediumKind::Perlite { 1.9 } else { 1.7 });
                let held = |scale: f64| (0..40).map(|i| retention(0.25 + 0.5 * i as f64, p.porosity, (residual, scale, n))).sum::<f64>() / 40.0;
                let (mut lo, mut hi) = (0.05f64, 200.0f64);
                for _ in 0..40 {
                    let mid = (lo * hi).sqrt();
                    if held(mid) < p.capacity { lo = mid } else { hi = mid }
                }
                (residual, lo, n)
            }
        };
        let dz = pot.height / LAYERS as f64;
        // After drainage a pot stays saturated at its bottom (perched water), so a low pot
        // is wetter than a high one. In open ground the subsoil pulls the water down.
        let full = std::array::from_fn(|l| {
            if pot.open { p.capacity } else { retention(pot.height - (l as f64 + 0.5) * dz, p.porosity, curve).max(1.05 * p.wilting) }
        });
        Soil {
            pot,
            volume: m.volume_l / LAYERS as f64,
            porosity: p.porosity,
            wilting: p.wilting,
            full,
            curve,
            microbes: if p.mineral { 6e-6 } else { 3e-6 },
            drains: m.drains,
            theta: full,
            salt: [0.0; LAYERS],
            oxygen: [AIR; LAYERS],
        }
    }

    /// Water held after free drainage, at the wilting point, and now (L)
    pub fn capacity(&self) -> f64 {
        self.full.iter().sum::<f64>() * self.volume
    }
    pub fn at_wilting(&self) -> f64 {
        self.wilting * LAYERS as f64 * self.volume
    }
    pub fn water(&self) -> f64 {
        self.theta.iter().sum::<f64>() * self.volume
    }

    /// Plant-available water of a layer (0 = wilting point, 1 = after drainage)
    pub fn available(&self, l: usize) -> f64 {
        ((self.theta[l] - self.wilting) / (self.full[l] - self.wilting)).clamp(0.0, 1.0)
    }

    /// Air-filled share of the volume of a layer
    pub fn air(&self, l: usize) -> f64 {
        (self.porosity - self.theta[l]).max(0.0)
    }

    /// Conductivity of the solution, as if the layer held the water it has after drainage
    pub fn ec(&self, l: usize) -> f64 {
        self.salt[l] / (self.full[l] * self.volume)
    }

    /// Conductivity that roots meet now; it rises as the layer dries
    pub fn ec_now(&self, l: usize) -> f64 {
        self.salt[l] / (self.theta[l].max(0.6 * self.wilting) * self.volume)
    }

    /// Water with dissolved salt (EC × L) poured on the surface; returns what runs off (L)
    pub fn pour(&mut self, litres: f64, salt: f64) -> f64 {
        let (mut water, mut load) = (litres, salt);
        for l in 0..LAYERS {
            let total = self.theta[l] * self.volume + water;
            let kept = total.min(self.full[l] * self.volume).max(self.theta[l] * self.volume);
            let all_salt = self.salt[l] + load;
            water = total - kept;
            load = if total > 0.0 { all_salt * water / total } else { 0.0 };
            self.theta[l] = kept / self.volume;
            self.salt[l] = all_salt - load;
        }
        if self.drains || water <= 0.0 {
            return water;
        }
        // Without holes the water rises from the bottom until it runs over
        for l in (0..LAYERS).rev() {
            let room = ((self.porosity - self.theta[l]) * self.volume).max(0.0);
            let stays = room.min(water);
            if water > 0.0 {
                let share = load * stays / water;
                self.salt[l] += share;
                load -= share;
            }
            self.theta[l] += stays / self.volume;
            water -= stays;
        }
        water
    }

    /// Takes out the water used today (L): a part evaporates from the surface, roots take
    /// the rest where they are active. Salt stays behind. Returns what could not be found.
    pub fn draw(&mut self, litres: f64, activity: &[f64; LAYERS]) -> f64 {
        let spare = |s: &Soil, l: usize| ((s.theta[l] - s.wilting) * s.volume).max(0.0);
        let surface = (0.08 * litres).min(spare(self, 0));
        self.theta[0] -= surface / self.volume;
        let mut left = litres - surface;
        for _ in 0..6 {
            let pull: [f64; LAYERS] = std::array::from_fn(|l| (activity[l] + 1e-6) * spare(self, l));
            let sum: f64 = pull.iter().sum();
            if left < 1e-9 || sum <= 0.0 {
                break;
            }
            let asked = left;
            for l in 0..LAYERS {
                let taken = (asked * pull[l] / sum).min(spare(self, l));
                self.theta[l] -= taken / self.volume;
                left -= taken;
            }
        }
        left
    }

    /// Capillary movement towards equilibrium with gravity. It is slow in dry media.
    pub fn settle(&mut self) {
        let water = mean(&self.theta);
        let dz = self.pot.height / LAYERS as f64;
        let at = |bottom: f64| -> [f64; LAYERS] {
            std::array::from_fn(|l| retention(bottom + self.pot.height - (l as f64 + 0.5) * dz, self.porosity, self.curve))
        };
        let (mut lo, mut hi) = (-self.pot.height, 20_000.0);
        for _ in 0..30 {
            let mid = 0.5 * (lo + hi);
            if mean(&at(mid)) > water { lo = mid } else { hi = mid }
        }
        let mut goal = at(0.5 * (lo + hi));
        let off = water / mean(&goal);
        goal.iter_mut().for_each(|g| *g *= off);
        let wet = ramp(water, self.wilting, mean(&self.full));
        let rate = 0.6 * wet * wet;
        // Downward flow through the lower face of each layer; it takes salt along
        let old = self.theta;
        let mut flow = 0.0;
        let mut salt = self.salt;
        for l in 0..LAYERS - 1 {
            flow += rate * (old[l] - goal[l]);
            let from = if flow > 0.0 { l } else { l + 1 };
            let moved = self.salt[from] * (flow / old[from].max(1e-6)).clamp(-0.5, 0.5);
            salt[l] -= moved;
            salt[l + 1] += moved;
        }
        for l in 0..LAYERS {
            self.theta[l] += rate * (goal[l] - old[l]);
            self.salt[l] = salt[l].max(0.0);
        }
    }

    /// Keeps the salt profile but sets the total to that of the crop's nutrient balance
    pub fn match_salt(&mut self, total: f64) {
        let sum: f64 = self.salt.iter().sum();
        if sum > 1e-12 {
            self.salt.iter_mut().for_each(|s| *s *= total / sum);
        } else {
            let water = self.capacity();
            self.salt = self.full.map(|f| total * f * self.volume / water);
        }
    }

    /// Steady oxygen profile: diffusion through the air-filled pores (Millington & Quirk)
    /// against respiration of roots (`live`, g per layer) and microbes
    pub fn breathe(&mut self, live: &[f64; LAYERS], temperature: f64) {
        let dz = self.pot.height / LAYERS as f64 / 100.0;
        let warm = 2f64.powf((temperature - 20.0) / 10.0);
        let diffusivity: [f64; LAYERS] =
            std::array::from_fn(|l| 2.0e-5 * self.air(l).powf(10.0 / 3.0) / self.porosity.powi(2) + 1e-11);
        let use_max: [f64; LAYERS] = std::array::from_fn(|l| {
            warm * (self.microbes + ROOT_RESPIRATION * live[l] / (self.volume / 1000.0)) / MOL_PER_KPA
        });
        // Conductance between neighbouring layers, and from the surface into the first one
        let g = |a: f64, b: f64| 2.0 * a * b / (a + b) / dz;
        let top = 2.0 * diffusivity[0] / dz;
        // Holes make up a tenth of the bottom
        let bottom = if self.pot.open || !self.drains { 0.0 } else { 0.2 * diffusivity[LAYERS - 1] / dz };
        for _ in 0..12 {
            // Tridiagonal system; uptake falls with the oxygen pressure (half at 0.5 kPa)
            let (mut c, mut d) = ([0.0; LAYERS], [0.0; LAYERS]);
            for l in 0..LAYERS {
                let up = if l == 0 { top } else { g(diffusivity[l - 1], diffusivity[l]) };
                let down = if l + 1 == LAYERS { bottom } else { g(diffusivity[l], diffusivity[l + 1]) };
                let sink = use_max[l] * dz / (self.oxygen[l] + 0.5);
                let mut diagonal = up + down + sink;
                let mut right = if l == 0 { top * AIR } else { 0.0 } + if l + 1 == LAYERS { bottom * AIR } else { 0.0 };
                if l > 0 {
                    diagonal -= up * c[l - 1];
                    right += up * d[l - 1];
                }
                c[l] = if l + 1 == LAYERS { 0.0 } else { down / diagonal };
                d[l] = right / diagonal;
            }
            let mut next = [0.0; LAYERS];
            for l in (0..LAYERS).rev() {
                next[l] = d[l] + if l + 1 == LAYERS { 0.0 } else { c[l] * next[l + 1] };
            }
            for l in 0..LAYERS {
                self.oxygen[l] = 0.5 * (self.oxygen[l] + next[l]);
            }
        }
    }
}

// ── Root network ────────────────────────────────────────────────────────────

/// Root respiration at 20 °C (mol O2 per g dry matter and s)
const ROOT_RESPIRATION: f64 = 2.5e-8;
/// Dry roots that fill the pores of the medium (g/L)
const DENSEST: f64 = 4.0;
/// Growth of tips in the best conditions (cm/day), greatest length (cm) and length of one
/// segment, for main roots and laterals of first and second order
const ORDER: [(f64, f64, f64); 3] = [(1.6, 200.0, 1.3), (0.9, 14.0, 1.1), (0.45, 5.0, 0.9)];
/// Thin roots die first
const FRAGILE: [f64; 3] = [0.35, 0.7, 1.0];
/// Days until a new root is covered with suberin and hardly takes up Ca and Fe any more
const YOUNG_DAYS: f64 = 10.0;
/// Old roots replaced per day
const TURNOVER: f64 = 0.008;

/// Share of new segments that branch, and share of `MAX_SEGMENTS` up to which laterals of
/// that order appear, so that the picture keeps room for main roots
const BRANCHING: [f64; 2] = [0.40, 0.16];
const ROOM: [f64; 3] = [1.0, 0.80, 0.55];

/// What kills roots
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Harm {
    Suffocation,
    Drought,
    Salt,
    Acid,
}

#[derive(Debug, Clone)]
struct Segment {
    end: [f64; 3],
    parent: Option<u32>,
    order: u8,
    born: i32,
    /// Dry mass of the segment and its fine roots (g)
    live: f64,
    /// The part of `live` that is not yet suberised (g)
    young: f64,
    dead: [f64; 4],
    /// Cut off from the plant by dead roots above
    severed: bool,
}

#[derive(Debug, Clone)]
struct Tip {
    segment: u32,
    direction: [f64; 3],
    order: u8,
    /// Growth not yet turned into a segment, and total length (cm)
    pending: f64,
    length: f64,
    vitality: f64,
}

/// Root zone with the roots in it
#[derive(Debug, Clone)]
pub struct Roots {
    pub soil: Soil,
    segments: Vec<Segment>,
    tips: Vec<Tip>,
    /// Laterals to come: (day, segment)
    buds: Vec<(i32, u32)>,
    day: i32,
    /// Live and dead mass by layer (g)
    live: [f64; LAYERS],
    /// Young, not yet suberised roots by layer (g), and what an unhindered plant would have
    young: [f64; LAYERS],
    young_expected: f64,
}

/// What the crop model needs to know about the roots
#[derive(Debug, Clone, Copy, Default, Serialize)]
pub struct RootDay {
    /// Live dry mass (g)
    pub live_g: f64,
    /// Share of all roots killed by lack of oxygen, drought, salt and acid
    pub dead: [f64; 4],
    /// Young roots relative to an unhindered plant (0-1); they take up Ca and Fe
    pub young: f64,
    /// Lowest oxygen pressure in the root zone (kPa)
    pub oxygen_min: f64,
    /// Available water in the upper and the lower third (0-1)
    pub water_top: f64,
    pub water_bottom: f64,
    /// Highest conductivity in a layer (mS/cm)
    pub ec_max: f64,
    /// Share of roots that run along the wall or the bottom
    pub at_wall: f64,
    /// Dry roots per litre of medium (g/L)
    pub density: f64,
    /// Share of the live roots in the lower half of the root zone
    pub lower_half: f64,
}

/// Picture of the root zone on one day
#[derive(Debug, Clone, Serialize)]
pub struct RootView {
    pub pot: Pot,
    /// End of every segment (mm; z down is negative), parent (-1 = collar), order
    pub ends: Vec<[i32; 3]>,
    pub parents: Vec<i32>,
    pub orders: Vec<u8>,
    /// Young tissue in percent of the live roots of the segment
    pub young: Vec<u8>,
    /// Percent of the roots of the segment killed by each `Harm`
    pub dead: Vec<[u8; 4]>,
    /// By layer from the surface down: water and air (% of volume), oxygen (kPa),
    /// EC (mS/cm), live and dead roots (g/L)
    pub water: [f64; LAYERS],
    pub air: [f64; LAYERS],
    pub oxygen: [f64; LAYERS],
    pub ec: [f64; LAYERS],
    pub live: [f64; LAYERS],
    pub dead_roots: [f64; LAYERS],
}

/// Conditions that all layers share on one day
#[derive(Debug, Clone, Copy)]
pub struct Climate {
    pub temperature: f64,
    pub ph: f64,
    /// Ca in the solution (mg/L)
    pub ca: f64,
}

/// Lack of the calcium that protects growing roots against acid (0-1). Arabidopsis needed
/// 25 µM Ca at pH 5.0, more than 250 at 4.8 and 750 at 4.5 (Koyama et al. 2001).
fn acid_stress(ph: f64, ca_mg_l: f64) -> f64 {
    let needed = 10f64.powf(1.4 + 3.0 * (5.0 - ph));
    let there = ca_mg_l / 40.08 * 1000.0;
    1.0 - ramp(there / needed, 0.0, 1.0)
}

impl Roots {
    /// Root system of a new plant with `mass` g of dry roots. Transplants bring the root
    /// ball of their old pot along.
    pub fn new(m: &Medium, start: StartStage, mass: f64) -> Roots {
        let soil = Soil::new(m);
        let (axes, days, ball_l): (usize, i32, f64) = match start {
            StartStage::Seedling => (1, 4, 0.05),
            StartStage::Transplant => (7, 9, 0.2),
            StartStage::Flowering => (9, 24, 1.5),
        };
        let mut r = Roots {
            soil,
            segments: vec![],
            tips: vec![],
            buds: vec![],
            day: -days,
            live: [0.0; LAYERS],
            young: [0.0; LAYERS],
            young_expected: 0.0,
        };
        for k in 0..axes {
            // The first root goes straight down, the others spread around it
            let around = k as f64 * 2.399_963;
            let out: f64 = if k == 0 { 0.05 } else { 0.5 + 0.5 * chance(k, 1) };
            r.segments.push(Segment { end: [0.0, 0.0, -0.8], parent: None, order: 0, born: r.day, live: 0.0, young: 0.0, dead: [0.0; 4], severed: false });
            r.tips.push(Tip {
                segment: k as u32,
                direction: normal([out * around.cos(), out * around.sin(), -1.0]),
                order: 0,
                pending: 0.0,
                length: 0.0,
                vitality: 1.0,
            });
        }
        let ball = Pot::new(ball_l.min(m.volume_l), false);
        for _ in 0..days {
            r.day += 1;
            r.elongate(&[1.0; LAYERS], ball);
            r.branch(&[1.0; LAYERS]);
        }
        let share = mass / r.segments.len() as f64;
        for i in 0..r.segments.len() {
            r.segments[i].live = share;
            r.segments[i].young = 0.5 * share;
            let l = r.layer(i);
            r.live[l] += share;
            r.young[l] += 0.5 * share;
        }
        r.young_expected = 0.5 * mass;
        r
    }

    fn layer(&self, segment: usize) -> usize {
        ((-self.segments[segment].end[2] / self.soil.pot.height * LAYERS as f64).max(0.0) as usize).min(LAYERS - 1)
    }

    /// Mass that takes up water and nutrients, by layer (g): live roots with enough oxygen
    pub fn activity(&self) -> [f64; LAYERS] {
        std::array::from_fn(|l| self.live[l] * ramp(self.soil.oxygen[l], 0.5, 4.0))
    }

    /// Oxygen in the pores for the present wetness and roots
    pub fn breathe(&mut self, temperature: f64) {
        self.soil.breathe(&self.live, temperature);
    }

    /// Conductivity where the active roots are (mS/cm)
    pub fn ec(&self) -> f64 {
        let activity = self.activity();
        let sum: f64 = activity.iter().sum();
        (0..LAYERS).map(|l| self.soil.ec(l) * if sum > 0.0 { activity[l] / sum } else { 1.0 / LAYERS as f64 }).sum()
    }

    /// Water within reach: availability where the active roots are (0-1)
    pub fn reachable(&self) -> f64 {
        // (without active roots: the mean of the medium, so that rot does not pass for drought)
        let activity = self.activity().map(|a| a + 1e-6);
        let sum: f64 = activity.iter().sum();
        (0..LAYERS).map(|l| activity[l] * self.soil.available(l)).sum::<f64>() / sum
    }

    /// Young roots with oxygen relative to those of an unhindered plant (0-1)
    pub fn young_share(&self) -> f64 {
        let there: f64 = (0..LAYERS).map(|l| self.young[l] * ramp(self.soil.oxygen[l], 0.5, 4.0)).sum();
        (there / self.young_expected.max(1e-9)).min(1.0)
    }

    /// One day: `carbon` (g) goes into roots, of which an unhindered plant would invest
    /// `usual`
    pub fn grow(&mut self, carbon: f64, usual: f64, climate: Climate) {
        self.day += 1;
        self.breathe(climate.temperature);
        let acid = acid_stress(climate.ph, climate.ca);
        let warm = ramp(climate.temperature, 8.0, 18.0) * ramp(climate.temperature, 40.0, 30.0);
        let dead_by_layer = self.dead_by_layer();

        // Quality of each layer for growth, and what kills roots there per day
        let growth: [f64; LAYERS] = std::array::from_fn(|l| {
            let s = &self.soil;
            let space = 1.0 - ((self.live[l] + dead_by_layer[l]) / s.volume / DENSEST).min(1.0);
            ramp(s.oxygen[l], 1.5, 8.0) * ramp(s.available(l), 0.03, 0.30) * ramp(s.ec_now(l), 16.0, 4.0) * (1.0 - acid) * space * warm
        });
        let harm: [[f64; 4]; LAYERS] = std::array::from_fn(|l| {
            let s = &self.soil;
            [
                0.30 * ramp(s.oxygen[l], 2.0, 0.3),
                0.08 * ramp(s.available(l), 0.08, 0.0),
                0.12 * ramp(s.ec_now(l), 9.0, 22.0),
                0.15 * acid,
            ]
        });

        self.wither(&harm);
        self.elongate(&growth, self.soil.pot);
        self.branch(&growth);

        // New mass goes where roots are young and conditions good; what finds no space or
        // no air is lost
        let weight: Vec<f64> = (0..self.segments.len())
            .map(|i| {
                let s = &self.segments[i];
                if s.severed { 0.0 } else { 0.12 + (-((self.day - s.born) as f64) / 12.0).exp() }
            })
            .collect();
        let sum: f64 = weight.iter().sum::<f64>().max(1e-9);
        // Roots compensate: good layers get what bad ones cannot use, up to twice their part
        let layers: Vec<usize> = (0..self.segments.len()).map(|i| self.layer(i)).collect();
        let usable: f64 = weight.iter().zip(&layers).map(|(w, &l)| w * growth[l]).sum::<f64>() / sum;
        let boost = (1.0 / usable.max(1e-9)).min(2.0);
        let stay = 1.0 - 1.0 / YOUNG_DAYS;
        self.young = [0.0; LAYERS];
        for i in 0..self.segments.len() {
            let l = layers[i];
            let gain = carbon * weight[i] / sum * growth[l] * boost;
            let s = &mut self.segments[i];
            s.live += gain;
            s.young = (s.young + gain) * stay;
            self.live[l] += gain;
            self.young[l] += self.segments[i].young;
        }
        self.young_expected = (self.young_expected + usual) * stay;
    }

    fn dead_by_layer(&self) -> [f64; LAYERS] {
        let mut dead = [0.0; LAYERS];
        for (i, s) in self.segments.iter().enumerate() {
            dead[self.layer(i)] += s.dead.iter().sum::<f64>();
        }
        dead
    }

    /// Death and decay
    fn wither(&mut self, harm: &[[f64; 4]; LAYERS]) {
        let mut live = [0.0; LAYERS];
        for i in 0..self.segments.len() {
            let l = self.layer(i);
            // Parents come first in the list, so losses pass on to all roots behind them
            let above = self.segments[i].parent.map(|p| self.segments[p as usize].clone());
            let cut = above.as_ref().is_some_and(|p| p.severed);
            let s = &mut self.segments[i];
            let mut rate = harm[l].map(|h| h * FRAGILE[s.order as usize]);
            if let (true, Some(p)) = (cut, above) {
                let worst = (0..4).max_by(|&a, &b| p.dead[a].total_cmp(&p.dead[b])).unwrap_or(0);
                rate[worst] += 0.25;
            }
            let total = rate.iter().sum::<f64>().min(0.6);
            let before = s.live;
            for (d, h) in s.dead.iter_mut().zip(rate) {
                *d = *d * 0.985 + if total > 0.0 { before * total * h / rate.iter().sum::<f64>() } else { 0.0 };
            }
            s.live = before * (1.0 - total) * (1.0 - TURNOVER);
            // Fine new roots are the first to go
            s.young *= 1.0 - (harm[l].iter().sum::<f64>()).max(total).min(1.0);
            let dead: f64 = s.dead.iter().sum();
            s.severed = cut || (dead > 0.0 && s.live < 0.06 * dead);
            live[l] += s.live;
        }
        self.live = live;

        // Tips are the most sensitive part. Behind a dead one new laterals appear.
        let (day, mut buds) = (self.day, vec![]);
        for t in &mut self.tips {
            let s = &self.segments[t.segment as usize];
            let l = ((-s.end[2] / self.soil.pot.height * LAYERS as f64).max(0.0) as usize).min(LAYERS - 1);
            t.vitality = (t.vitality + 0.05 - 2.0 * harm[l].iter().sum::<f64>()).min(1.0);
            if s.severed {
                t.vitality = 0.0;
            } else if t.vitality <= 0.0 && t.order < 2 {
                buds.push((day + 5, t.segment));
            }
        }
        self.tips.retain(|t| t.vitality > 0.0);
        self.buds.append(&mut buds);
    }

    fn elongate(&mut self, growth: &[f64; LAYERS], pot: Pot) {
        for k in 0..self.tips.len() {
            let t = self.tips[k].clone();
            let order = t.order as usize;
            let (rate, longest, step) = ORDER[order];
            if t.length >= longest {
                continue;
            }
            let grown = rate * growth[self.layer(t.segment as usize)] * (0.7 + 0.6 * chance(k, t.segment as usize));
            let mut pending = t.pending + grown;
            let (mut segment, mut direction) = (t.segment, t.direction);
            while pending >= step && (self.segments.len() as f64) < ROOM[order] * MAX_SEGMENTS as f64 {
                pending -= step;
                let from = self.segments[segment as usize].end;
                let id = self.segments.len();
                // Main roots follow gravity, laterals hardly; stones and pores deflect both
                let pull = [0.10, 0.03, 0.0][order];
                let bend = |axis: usize| 0.5 * (chance(id, axis + 2) - 0.5);
                direction = normal([direction[0] + bend(0), direction[1] + bend(1), direction[2] + bend(2) - pull]);
                let end;
                (end, direction) = advance(from, direction, step, pot);
                self.segments.push(Segment { end, parent: Some(segment), order: t.order, born: self.day, live: 0.0, young: 0.0, dead: [0.0; 4], severed: false });
                segment = id as u32;
                if order < 2 && chance(id, 7) < BRANCHING[order] {
                    self.buds.push((self.day + 4, segment));
                }
            }
            let tip = &mut self.tips[k];
            tip.pending = pending.min(step);
            tip.length += grown;
            tip.segment = segment;
            tip.direction = direction;
        }
    }

    /// Laterals appear a few days behind the tip, if the place is good
    fn branch(&mut self, growth: &[f64; LAYERS]) {
        let due: Vec<u32> = self.buds.iter().filter(|b| b.0 <= self.day).map(|b| b.1).collect();
        self.buds.retain(|b| b.0 > self.day);
        for segment in due {
            let s = &self.segments[segment as usize];
            if s.severed || self.segments.len() as f64 >= ROOM[s.order as usize + 1] * MAX_SEGMENTS as f64 {
                continue;
            }
            if growth[self.layer(segment as usize)] < 0.1 {
                // waits for better times
                self.buds.push((self.day + 3, segment));
                continue;
            }
            let around = 2.0 * std::f64::consts::PI * chance(segment as usize, 11 + self.day.unsigned_abs() as usize);
            self.tips.push(Tip {
                segment,
                direction: normal([around.cos(), around.sin(), -0.25]),
                order: s.order + 1,
                pending: 0.0,
                length: 0.0,
                vitality: 1.0,
            });
        }
    }

    pub fn summary(&self) -> RootDay {
        let pot = self.soil.pot;
        let live: f64 = self.live.iter().sum();
        let mut dead = [0.0; 4];
        let mut wall = 0.0;
        for s in &self.segments {
            (0..4).for_each(|h| dead[h] += s.dead[h]);
            if !pot.open && (s.end[0].hypot(s.end[1]) > 0.93 * pot.radius || -s.end[2] > pot.height - 0.07 * pot.radius) {
                wall += s.live + s.dead.iter().sum::<f64>();
            }
        }
        let all = (live + dead.iter().sum::<f64>()).max(1e-9);
        let available: [f64; LAYERS] = std::array::from_fn(|l| self.soil.available(l));
        RootDay {
            live_g: live,
            dead: dead.map(|d| d / all),
            young: self.young_share(),
            oxygen_min: self.soil.oxygen.iter().copied().fold(AIR, f64::min),
            water_top: available[..3].iter().sum::<f64>() / 3.0,
            water_bottom: available[LAYERS - 3..].iter().sum::<f64>() / 3.0,
            ec_max: (0..LAYERS).map(|l| self.soil.ec(l)).fold(0.0, f64::max),
            at_wall: wall / all,
            density: all / (self.soil.volume * LAYERS as f64),
            lower_half: self.live[LAYERS / 2..].iter().sum::<f64>() / live.max(1e-9),
        }
    }

    pub fn view(&self) -> RootView {
        let round = |x: f64| (x * 100.0).round() / 100.0;
        let soil = &self.soil;
        let dead = self.dead_by_layer();
        RootView {
            pot: soil.pot,
            ends: self.segments.iter().map(|s| s.end.map(|x| (x * 10.0).round() as i32)).collect(),
            parents: self.segments.iter().map(|s| s.parent.map_or(-1, |p| p as i32)).collect(),
            orders: self.segments.iter().map(|s| s.order).collect(),
            young: self.segments.iter().map(|s| (100.0 * s.young / s.live.max(1e-12)).min(100.0).round() as u8).collect(),
            dead: self
                .segments
                .iter()
                .map(|s| {
                    let all = s.live + s.dead.iter().sum::<f64>();
                    s.dead.map(|d| if all > 0.0 { (100.0 * d / all).round() as u8 } else { 0 })
                })
                .collect(),
            water: std::array::from_fn(|l| round(100.0 * soil.theta[l])),
            air: std::array::from_fn(|l| round(100.0 * soil.air(l))),
            oxygen: soil.oxygen.map(round),
            ec: std::array::from_fn(|l| round(soil.ec(l))),
            live: std::array::from_fn(|l| round(self.live[l] / soil.volume)),
            dead_roots: dead.map(|d| round(d / soil.volume)),
        }
    }
}

fn normal(v: [f64; 3]) -> [f64; 3] {
    let n = v.iter().map(|x| x * x).sum::<f64>().sqrt().max(1e-9);
    v.map(|x| x / n)
}

/// Next point of a root. At a wall it cannot pass, the root keeps only the part of its
/// direction that runs along the wall.
fn advance(from: [f64; 3], direction: [f64; 3], step: f64, pot: Pot) -> ([f64; 3], [f64; 3]) {
    let mut d = direction;
    let next = |d: [f64; 3]| [0, 1, 2].map(|k| from[k] + d[k] * step);
    let wall = pot.radius - 0.2;
    if !pot.open && next(d)[0].hypot(next(d)[1]) > wall {
        let r = from[0].hypot(from[1]).max(1e-9);
        let out = [from[0] / r, from[1] / r];
        let outward = d[0] * out[0] + d[1] * out[1];
        if outward > 0.0 {
            d = normal([d[0] - outward * out[0], d[1] - outward * out[1], d[2]]);
        }
    }
    if next(d)[2] < -(pot.height - 0.2) {
        d = normal([d[0] + 1e-3, d[1], d[2].max(0.0)]);
    }
    if next(d)[2] > -0.3 {
        d = normal([d[0] + 1e-3, d[1], d[2].min(-0.05)]);
    }
    let mut p = next(d);
    let r = p[0].hypot(p[1]);
    if !pot.open && r > wall {
        (p[0], p[1]) = (p[0] * wall / r, p[1] * wall / r);
    }
    p[2] = p[2].clamp(-(pot.height - 0.1), -0.1);
    (p, d)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crop::{simulate, simulate_roots, Cultivation, Irrigation};

    fn medium(kind: MediumKind, volume_l: f64) -> Medium {
        Medium { kind, volume_l, ..Cultivation::default().medium }
    }

    #[test]
    fn soil_keeps_water_and_salt() {
        for (kind, drains) in [(MediumKind::Peat, true), (MediumKind::Clay, true), (MediumKind::Coco, false)] {
            let mut s = Soil::new(&Medium { drains, ..medium(kind, 5.0) });
            s.match_salt(4.0);
            let mut activity = [0.0; LAYERS];
            activity[..4].fill(1.0);
            for day in 0..40 {
                let (water, salt) = (s.water(), s.salt.iter().sum::<f64>());
                let poured = if day % 4 == 0 { 1.5 } else { 0.0 };
                let away = s.pour(poured, 0.2 * poured);
                assert!((s.water() - (water + poured - away)).abs() < 1e-9);
                let kept = s.salt.iter().sum::<f64>();
                assert!(kept <= salt + 0.2 * poured + 1e-9 && (away > 0.0 || (kept - salt - 0.2 * poured).abs() < 1e-9));
                let before = s.water();
                let missing = s.draw(0.3, &activity);
                s.settle();
                assert!((s.water() - (before - 0.3 + missing)).abs() < 1e-9, "day {day}");
                assert!((s.salt.iter().sum::<f64>() - kept).abs() < 1e-6, "day {day}");
                assert!(s.theta.iter().all(|&t| t > 0.0 && t <= s.porosity + 1e-9), "{:?}", s.theta);
            }
        }
    }

    #[test]
    fn low_pots_are_wetter_and_garden_soil_lacks_air() {
        let air = |kind, volume| {
            let s = Soil::new(&medium(kind, volume));
            (0..LAYERS).map(|l| s.air(l)).sum::<f64>() / LAYERS as f64
        };
        assert!(air(MediumKind::Peat, 1.0) < air(MediumKind::Peat, 30.0));
        // Recommended for pots: at least 10% air
        assert!(air(MediumKind::Peat, 10.0) > 0.15 && air(MediumKind::Loam, 10.0) < 0.10);
        let ground = Soil::new(&Medium { in_ground: true, ..medium(MediumKind::Loam, 50.0) });
        assert!(ground.air(LAYERS - 1) > 0.10);
    }

    #[test]
    fn oxygen_falls_with_depth_and_vanishes_under_water() {
        let mut s = Soil::new(&medium(MediumKind::Loam, 10.0));
        s.breathe(&[0.5; LAYERS], 22.0);
        assert!(s.oxygen.windows(2).take(LAYERS - 2).all(|o| o[1] <= o[0] + 1e-9), "{:?}", s.oxygen);
        s.theta = [s.porosity; LAYERS];
        (0..5).for_each(|_| s.breathe(&[0.5; LAYERS], 22.0));
        assert!(s.oxygen[2] < 0.5, "{:?}", s.oxygen);
        // Without respiration there is no gradient
        let mut idle = Soil { microbes: 0.0, ..Soil::new(&medium(MediumKind::Loam, 10.0)) };
        idle.breathe(&[0.0; LAYERS], 22.0);
        assert!(idle.oxygen.iter().all(|o| (o - AIR).abs() < 1e-6));
    }

    #[test]
    fn healthy_roots_fill_the_pot_and_stay_in_it() {
        let c = Cultivation::default();
        let (r, views) = simulate_roots(&c, &[c.days]);
        let (v, last) = (&views[0], &r.last().roots);
        assert!(last.dead.iter().sum::<f64>() < 0.03 && last.young > 0.8, "{last:?}");
        let deepest = v.ends.iter().map(|e| -e[2]).max().unwrap() as f64 / 10.0;
        assert!(deepest > 0.9 * v.pot.height);
        assert!(v.ends.iter().all(|e| (e[0] as f64).hypot(e[1] as f64) <= 10.0 * v.pot.radius && e[2] <= 0));
        assert!(v.parents.iter().enumerate().all(|(i, &p)| p < i as i32), "parents come first");
    }

    #[test]
    fn each_mistake_kills_roots_in_its_own_way_and_place() {
        let run = |change: &dyn Fn(&mut Cultivation)| {
            let mut c = Cultivation::default();
            change(&mut c);
            simulate(&c).last().roots
        };
        let drowned = run(&|c| {
            c.medium.drains = false;
            c.irrigation = Irrigation { when_dry: false, litres: 2.0, every_days: 1 };
        });
        assert!(drowned.dead[Harm::Suffocation as usize] > 0.9, "{drowned:?}");
        let sips = run(&|c| c.irrigation = Irrigation { when_dry: false, litres: 0.3, every_days: 1 });
        assert!(sips.dead[Harm::Drought as usize] > 0.3 && sips.water_bottom < sips.water_top, "{sips:?}");
        let burnt = run(&|c| c.fertilizers.iter_mut().for_each(|f| (f.dose, f.every) = (6.0, 1)));
        assert!(burnt.dead[Harm::Salt as usize] > 0.1, "{burnt:?}");
        // The same clay suffocates roots in a pot but not in open ground, where it drains
        let clay = |open: bool| {
            run(&|c| {
                c.medium.kind = MediumKind::Clay;
                c.medium.in_ground = open;
            })
        };
        assert!(clay(false).dead[0] > 0.3 && clay(true).dead[0] < 0.5 * clay(false).dead[0], "{:?} {:?}", clay(false), clay(true));
        let small = run(&|c| c.medium.volume_l = 3.0);
        assert!(small.at_wall > 0.3 && small.density > 1.5 && small.young < 0.7, "{small:?}");
    }

    #[test]
    fn calcium_protects_roots_against_acid() {
        assert_eq!(acid_stress(6.0, 40.0), 0.0);
        assert!(acid_stress(4.5, 10.0) > 0.5 && acid_stress(4.5, 100.0) < 0.05);
    }
}
