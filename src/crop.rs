//! Cultivation model: a daily water, nutrient, pH and growth balance of one pepper
//! plant in real units, driven by what a grower can measure or read off a label.
//!
//! The chain is: light → growth → demand for water and nutrients → what the root
//! solution (water + fertilizer + medium, at its current pH and salinity) can supply
//! → tissue concentrations → growth and symptoms. Equations, sources and limits are
//! documented in `docs/MODEL.md`.

use crate::roots::{Climate as RootClimate, RootDay, RootView, Roots};
use serde::{Deserialize, Serialize};

// ── Inputs ──────────────────────────────────────────────────────────────────

/// How the grower describes light. Everything is converted to a daily light
/// integral (DLI, mol PAR per m² and day).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum Light {
    /// Measured or known DLI
    Dli { dli: f64 },
    /// Hours of direct sun on the plant per day
    Sun { hours: f64, month: u32, latitude: f64, place: Place },
    /// Lamp with known PPFD (µmol/m²/s) at the canopy
    Lamp { ppfd: f64, hours: f64 },
    /// Average reading of a lux meter
    Lux { lux: f64, hours: f64, source: LuxSource },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Place {
    Outdoor,
    Balcony,
    Greenhouse,
    Windowsill,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LuxSource {
    Sun,
    WhiteLed,
}

/// mol of PAR photons per MJ of global solar radiation
const MOL_PER_MJ_SUN: f64 = 2.06;

impl Light {
    pub fn dli(&self) -> f64 {
        match *self {
            Light::Dli { dli } => dli,
            Light::Lamp { ppfd, hours } => ppfd * hours * 0.0036,
            Light::Lux { lux, hours, source } => {
                let lux_per_ppfd = match source {
                    LuxSource::Sun => 54.0,
                    LuxSource::WhiteLed => 67.0,
                };
                lux / lux_per_ppfd * hours * 0.0036
            }
            Light::Sun { hours, month, latitude, place } => {
                let (ra, daylength) = extraterrestrial(month, latitude);
                // (share of open sky seen, transmission of direct sun)
                let (sky, direct) = match place {
                    Place::Outdoor => (1.0, 1.0),
                    Place::Balcony => (0.5, 1.0),
                    Place::Greenhouse => (0.7, 0.7),
                    Place::Windowsill => (0.25, 0.5),
                };
                let sun = (hours / daylength.max(0.1)).min(1.0);
                // Ångström-Prescott with FAO-56 coefficients
                ra * (0.25 * sky + 0.5 * sun * direct) * MOL_PER_MJ_SUN
            }
        }
    }

    /// Heat load (MJ/m²/day) that comes with the light and drives transpiration
    fn radiation(&self) -> f64 {
        match self {
            Light::Lamp { .. } | Light::Lux { source: LuxSource::WhiteLed, .. } => self.dli() * 0.25,
            _ => self.dli() / MOL_PER_MJ_SUN,
        }
    }
}

/// Extraterrestrial radiation (MJ/m²/day) and day length (h) at mid-month, FAO-56
fn extraterrestrial(month: u32, latitude: f64) -> (f64, f64) {
    use std::f64::consts::PI;
    let j = 30.4 * month as f64 - 15.0;
    let phi = latitude.to_radians();
    let dr = 1.0 + 0.033 * (2.0 * PI * j / 365.0).cos();
    let delta = 0.409 * (2.0 * PI * j / 365.0 - 1.39).sin();
    let ws = (-phi.tan() * delta.tan()).clamp(-1.0, 1.0).acos();
    let ra = 37.586 * dr * (ws * phi.sin() * delta.sin() + phi.cos() * delta.cos() * ws.sin());
    (ra, 24.0 / PI * ws)
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Climate {
    pub t_day: f64,
    pub t_night: f64,
    /// Relative humidity by day (%)
    pub humidity: f64,
    /// Rain reaching the pot or bed (mm per week)
    pub rain_mm_week: f64,
}

impl Default for Climate {
    fn default() -> Self {
        Self { t_day: 25.0, t_night: 17.0, humidity: 60.0, rain_mm_week: 0.0 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediumKind {
    Peat,
    Coco,
    Loam,
    Sand,
    Clay,
    Perlite,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Medium {
    pub kind: MediumKind,
    /// Root zone volume (L): pot size, or ~40-60 L in open ground
    pub volume_l: f64,
    /// Ground bed instead of a pot (rain is collected from the whole plant spacing)
    pub in_ground: bool,
    pub ph: f64,
    /// Drainage holes / free drainage
    pub drains: bool,
    /// Plant-available contents from a soil test (mg per L of medium); typical values
    /// for the medium are used where missing
    pub n: Option<f64>,
    pub p: Option<f64>,
    pub k: Option<f64>,
    pub ca: Option<f64>,
    pub mg: Option<f64>,
}

impl Default for Medium {
    fn default() -> Self {
        Self {
            kind: MediumKind::Peat,
            volume_l: 15.0,
            in_ground: false,
            ph: 6.0,
            drains: true,
            n: None,
            p: None,
            k: None,
            ca: None,
            mg: None,
        }
    }
}

/// Physical and chemical properties of a medium, per litre
#[derive(Debug, Clone, Copy, Serialize)]
pub struct MediumProps {
    /// Water content at container/field capacity, at wilting and at saturation (L/L)
    pub capacity: f64,
    pub wilting: f64,
    pub porosity: f64,
    /// Acid or base needed to move pH by one unit (meq/L)
    pub ph_buffer: f64,
    /// Typical available N, P, K, Ca, Mg (mg/L)
    pub content: [f64; 5],
    /// Sorbed-to-dissolved partition of NH4, P, K, Ca, Mg (L/L)
    pub kd: [f64; 5],
    /// N mineralized from organic matter (mg/L/day)
    pub mineralization: f64,
    /// Supply of Fe by the medium itself (fraction of demand at low pH) and the pH at
    /// which it has dropped to half
    pub native_fe: (f64, f64),
    /// Mineral soils hold carbonates above pH ~7.2, which buffer strongly
    pub mineral: bool,
}

impl MediumKind {
    pub fn props(self) -> MediumProps {
        let p = |capacity, wilting, porosity, ph_buffer, content, kd, mineralization, native_fe, mineral| MediumProps {
            capacity, wilting, porosity, ph_buffer, content, kd, mineralization, native_fe, mineral,
        };
        match self {
            // Limed potting mix with a starter charge
            MediumKind::Peat => p(0.60, 0.15, 0.85, 25.0, [150.0, 80.0, 180.0, 1000.0, 150.0], [2.0, 3.0, 1.0, 8.0, 4.0], 0.1, (1.0, 7.0), false),
            MediumKind::Coco => p(0.60, 0.12, 0.88, 15.0, [10.0, 10.0, 150.0, 100.0, 40.0], [1.0, 1.0, 1.0, 2.0, 1.4], 0.0, (0.6, 6.9), false),
            MediumKind::Loam => p(0.32, 0.13, 0.48, 35.0, [40.0, 60.0, 180.0, 2000.0, 180.0], [4.0, 100.0, 5.0, 15.0, 8.0], 0.25, (1.0, 7.8), true),
            MediumKind::Sand => p(0.18, 0.06, 0.42, 10.0, [20.0, 30.0, 60.0, 500.0, 50.0], [1.0, 40.0, 2.0, 5.0, 3.0], 0.1, (0.9, 7.6), true),
            MediumKind::Clay => p(0.42, 0.24, 0.50, 70.0, [50.0, 50.0, 250.0, 4000.0, 400.0], [8.0, 150.0, 10.0, 30.0, 16.0], 0.3, (1.0, 7.8), true),
            MediumKind::Perlite => p(0.35, 0.08, 0.90, 1.5, [0.0; 5], [0.0; 5], 0.0, (0.0, 6.5), false),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Water {
    /// pH of the water as poured (after acidifying, if any)
    pub ph: f64,
    pub ca: f64,
    pub mg: f64,
    pub na: f64,
    /// Bicarbonate of the untreated water (mg/L); estimated from Ca and Mg if missing
    pub hco3: Option<f64>,
}

impl Default for Water {
    fn default() -> Self {
        Self { ph: 7.4, ca: 60.0, mg: 10.0, na: 15.0, hco3: Some(180.0) }
    }
}

impl Water {
    /// Bicarbonate in the analysis, or 80% of hardness (typical of groundwater)
    pub fn bicarbonate(&self) -> f64 {
        self.hco3.unwrap_or((self.ca / 20.04 + self.mg / 12.15) * 0.8 * 61.0)
    }

    /// Alkalinity (meq/L) that actually reaches the medium. Below pH 6.35 (pKa of
    /// carbonic acid) most of the bicarbonate has already been turned into CO2.
    pub fn alkalinity(&self) -> f64 {
        self.bicarbonate() / 61.0 / (1.0 + 10f64.powf(6.35 - self.ph))
    }

    /// Total hardness in German degrees
    pub fn hardness_dh(&self) -> f64 {
        (self.ca / 20.04 + self.mg / 12.15) * 2.8
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Irrigation {
    /// Water when half of the available water is used up (but at least every 5 days),
    /// until it drains slightly;
    /// `litres` and `every_days` are then ignored
    pub when_dry: bool,
    pub litres: f64,
    pub every_days: u32,
}

impl Default for Irrigation {
    fn default() -> Self {
        Self { when_dry: true, litres: 1.0, every_days: 1 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IronForm {
    /// No iron, or an unchelated salt
    Salt,
    Edta,
    Dtpa,
    Eddha,
}

impl IronForm {
    /// pH at which half of the iron has been lost from solution
    fn half_ph(self) -> f64 {
        match self {
            IronForm::Salt => 6.0,
            IronForm::Edta => 6.8,
            IronForm::Dtpa => 7.5,
            IronForm::Eddha => 9.5,
        }
    }
}

/// One fertilizer as printed on its label (% by weight, oxides as customary)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Fertilizer {
    pub name: String,
    pub n_no3: f64,
    pub n_nh4: f64,
    /// Urea or organically bound N
    pub n_urea: f64,
    pub p2o5: f64,
    pub k2o: f64,
    pub cao: f64,
    pub mgo: f64,
    pub fe: f64,
    pub fe_form: IronForm,
    /// Contains sulfate (matters for mixing with calcium)
    pub sulfate: bool,
    /// Liquid products: g per ml
    pub density: f64,
    /// How it is applied: g (or ml) per litre of water, or g (ml) per plant
    pub per_litre: bool,
    pub dose: f64,
    /// `per_litre`: with every n-th watering; otherwise every n days
    pub every: u32,
    /// Slow release: days over which a dose dissolves, 0 = at once
    pub release_days: f64,
}

impl Default for Fertilizer {
    fn default() -> Self {
        Self {
            name: String::new(),
            n_no3: 0.0,
            n_nh4: 0.0,
            n_urea: 0.0,
            p2o5: 0.0,
            k2o: 0.0,
            cao: 0.0,
            mgo: 0.0,
            fe: 0.0,
            fe_form: IronForm::Salt,
            sulfate: false,
            density: 1.0,
            per_litre: true,
            dose: 1.0,
            every: 1,
            release_days: 0.0,
        }
    }
}

/// Oxide → element conversion by molar mass
pub const P_IN_P2O5: f64 = 0.4364;
pub const K_IN_K2O: f64 = 0.8301;
pub const CA_IN_CAO: f64 = 0.7147;
pub const MG_IN_MGO: f64 = 0.6030;

impl Fertilizer {
    pub fn total_n(&self) -> f64 {
        self.n_no3 + self.n_nh4 + self.n_urea
    }

    fn salts(&self, grams: f64) -> Salts {
        let mg = grams * 10.0; // g · % → mg
        Salts {
            urea: self.n_urea * mg,
            nh4: self.n_nh4 * mg,
            no3: self.n_no3 * mg,
            p: self.p2o5 * P_IN_P2O5 * mg,
            k: self.k2o * K_IN_K2O * mg,
            ca: self.cao * CA_IN_CAO * mg,
            mg: self.mgo * MG_IN_MGO * mg,
            na: 0.0,
        }
    }

    /// Element concentrations in the ready solution (mg/L): N, P, K, Ca, Mg, Fe
    pub fn solution_ppm(&self) -> [f64; 6] {
        let s = self.salts(self.dose * self.density);
        [s.urea + s.nh4 + s.no3, s.p, s.k, s.ca, s.mg, self.fe * self.dose * self.density * 10.0]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PepperType {
    /// Large-fruited sweet pepper (C. annuum)
    Bell,
    /// Small-fruited annuum (cayenne, jalapeño)
    AnnuumChili,
    /// Habanero and relatives
    Chinense,
    Baccatum,
    /// Tabasco, piri-piri
    Frutescens,
}

struct Traits {
    /// Fresh mass of one fruit (g), its dry matter fraction
    fruit_g: f64,
    fruit_dm: f64,
    /// Thermal time from emergence to first flower (°C·d above 10 °C)
    flowering_tt: f64,
    /// Susceptibility to blossom-end rot (large fruits are the most prone)
    ber: f64,
    /// Shift of the upper temperature limits for fruit set (°C)
    heat: f64,
}

impl PepperType {
    fn traits(self) -> Traits {
        let t = |fruit_g, fruit_dm, flowering_tt, ber, heat| Traits { fruit_g, fruit_dm, flowering_tt, ber, heat };
        match self {
            PepperType::Bell => t(160.0, 0.075, 950.0, 1.0, 0.0),
            PepperType::AnnuumChili => t(15.0, 0.11, 900.0, 0.7, 1.0),
            PepperType::Chinense => t(10.0, 0.11, 1200.0, 0.5, 2.0),
            PepperType::Baccatum => t(12.0, 0.11, 1150.0, 0.5, 1.0),
            PepperType::Frutescens => t(2.0, 0.20, 1200.0, 0.2, 2.0),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StartStage {
    Seedling,
    Transplant,
    Flowering,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Plant {
    pub kind: PepperType,
    pub start: StartStage,
    /// Ground area available to one plant (m²)
    pub spacing_m2: f64,
}

impl Default for Plant {
    fn default() -> Self {
        Self { kind: PepperType::AnnuumChili, start: StartStage::Transplant, spacing_m2: 0.25 }
    }
}

/// Everything the grower tells about the crop
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Cultivation {
    pub light: Light,
    pub climate: Climate,
    pub medium: Medium,
    pub water: Water,
    pub irrigation: Irrigation,
    pub fertilizers: Vec<Fertilizer>,
    pub plant: Plant,
    /// Days under these conditions
    pub days: u32,
    /// Symptoms seen on the real plant, compared with the simulated ones
    pub observed: Vec<crate::diagnosis::Symptom>,
}

impl Default for Cultivation {
    fn default() -> Self {
        Self {
            light: Light::Sun { hours: 8.0, month: 7, latitude: 52.0, place: Place::Outdoor },
            climate: Climate::default(),
            medium: Medium::default(),
            water: Water::default(),
            irrigation: Irrigation::default(),
            fertilizers: vec![Fertilizer { dose: 1.0, every: 2, ..catalog()[0].clone() }],
            plant: Plant::default(),
            days: 75,
            observed: vec![],
        }
    }
}

/// Common fertilizer types with typical label values. The first one is the default.
pub fn catalog() -> Vec<Fertilizer> {
    let f = Fertilizer::default;
    let s = |x: &str| x.to_string();
    use IronForm::*;
    vec![
        Fertilizer { name: s("NPK 15-5-15 + Ca + Mg (krystaliczny)"), n_no3: 11.8, n_nh4: 1.1, n_urea: 2.1, p2o5: 5.0, k2o: 15.0, cao: 5.6, mgo: 3.3, fe: 0.1, fe_form: Edta, ..f() },
        Fertilizer { name: s("NPK 20-20-20 (krystaliczny)"), n_no3: 5.8, n_nh4: 3.9, n_urea: 10.3, p2o5: 20.0, k2o: 20.0, fe: 0.1, fe_form: Edta, ..f() },
        Fertilizer { name: s("NPK 6-12-36 + 3 MgO (na owocowanie)"), n_no3: 4.5, n_nh4: 1.5, p2o5: 12.0, k2o: 36.0, mgo: 3.0, fe: 0.1, fe_form: Dtpa, sulfate: true, ..f() },
        Fertilizer { name: s("Płynny do pomidorów i papryki, NPK 4-5-8"), n_no3: 2.0, n_nh4: 1.0, n_urea: 1.0, p2o5: 5.0, k2o: 8.0, mgo: 0.3, fe: 0.03, fe_form: Edta, density: 1.2, dose: 5.0, ..f() },
        Fertilizer { name: s("Biohumus płynny"), n_no3: 0.05, n_urea: 0.1, p2o5: 0.05, k2o: 0.3, dose: 20.0, ..f() },
        Fertilizer { name: s("Saletra wapniowa 15,5 N + 26 CaO"), n_no3: 14.4, n_nh4: 1.1, cao: 26.0, dose: 0.8, ..f() },
        Fertilizer { name: s("Saletra potasowa 13,5-0-46"), n_no3: 13.5, k2o: 46.0, dose: 0.5, ..f() },
        Fertilizer { name: s("Fosforan monopotasowy 0-52-34"), p2o5: 52.0, k2o: 34.0, dose: 0.2, ..f() },
        Fertilizer { name: s("Siarczan magnezu 16 MgO"), mgo: 16.0, sulfate: true, dose: 0.5, ..f() },
        Fertilizer { name: s("Saletra amonowa 34"), n_no3: 17.0, n_nh4: 17.0, dose: 0.5, ..f() },
        Fertilizer { name: s("Siarczan amonu 21"), n_nh4: 21.0, sulfate: true, dose: 0.5, ..f() },
        Fertilizer { name: s("Mocznik 46"), n_urea: 46.0, dose: 0.3, ..f() },
        Fertilizer { name: s("Chelat żelaza EDDHA 6 Fe"), fe: 6.0, fe_form: Eddha, dose: 0.03, ..f() },
        Fertilizer { name: s("Otoczkowany 15-9-12 (5-6 mies.)"), n_no3: 6.6, n_nh4: 8.4, p2o5: 9.0, k2o: 12.0, mgo: 2.0, fe: 0.4, fe_form: Edta, per_litre: false, dose: 60.0, every: 170, release_days: 170.0, ..f() },
        Fertilizer { name: s("Obornik kurzy granulowany 4-3-2,5"), n_nh4: 0.8, n_urea: 3.2, p2o5: 3.0, k2o: 2.5, cao: 8.0, mgo: 1.0, per_litre: false, dose: 60.0, every: 45, release_days: 60.0, ..f() },
    ]
}

impl Cultivation {
    pub fn validate(&self) -> Result<(), String> {
        let range = |name: &str, v: f64, lo: f64, hi: f64| {
            if v.is_finite() && (lo..=hi).contains(&v) {
                Ok(())
            } else {
                Err(format!("{name}: {v} jest poza zakresem {lo}–{hi}"))
            }
        };
        match self.light {
            Light::Dli { dli } => range("DLI", dli, 0.0, 70.0)?,
            Light::Sun { hours, month, latitude, .. } => {
                range("Godziny słońca", hours, 0.0, 24.0)?;
                range("Miesiąc", month as f64, 1.0, 12.0)?;
                range("Szerokość geograficzna", latitude, -65.0, 65.0)?;
            }
            Light::Lamp { ppfd, hours } => {
                range("PPFD", ppfd, 0.0, 2500.0)?;
                range("Godziny świecenia", hours, 0.0, 24.0)?;
            }
            Light::Lux { lux, hours, .. } => {
                range("Natężenie w luksach", lux, 0.0, 130_000.0)?;
                range("Godziny światła", hours, 0.0, 24.0)?;
            }
        }
        range("DLI", self.light.dli(), 0.0, 90.0)?;
        range("Temperatura w dzień", self.climate.t_day, 0.0, 50.0)?;
        range("Temperatura w nocy", self.climate.t_night, -5.0, 45.0)?;
        range("Wilgotność powietrza", self.climate.humidity, 5.0, 100.0)?;
        range("Opady", self.climate.rain_mm_week, 0.0, 300.0)?;
        range("Objętość podłoża", self.medium.volume_l, 0.2, 500.0)?;
        range("pH podłoża", self.medium.ph, 3.5, 9.0)?;
        for (name, v) in [("N", self.medium.n), ("P", self.medium.p), ("K", self.medium.k), ("Ca", self.medium.ca), ("Mg", self.medium.mg)] {
            if let Some(v) = v {
                range(&format!("Zawartość {name} w podłożu"), v, 0.0, 30_000.0)?;
            }
        }
        range("pH wody", self.water.ph, 3.0, 10.0)?;
        range("Ca w wodzie", self.water.ca, 0.0, 600.0)?;
        range("Mg w wodzie", self.water.mg, 0.0, 300.0)?;
        range("Na w wodzie", self.water.na, 0.0, 2000.0)?;
        range("HCO3 w wodzie", self.water.bicarbonate(), 0.0, 1500.0)?;
        range("Ilość wody na podlanie", self.irrigation.litres, 0.0, 200.0)?;
        range("Odstęp podlewania", self.irrigation.every_days as f64, 1.0, 60.0)?;
        range("Rozstawa", self.plant.spacing_m2, 0.02, 4.0)?;
        range("Liczba dni", self.days as f64, 7.0, 240.0)?;
        if self.fertilizers.len() > 8 {
            return Err("Najwyżej 8 nawozów".into());
        }
        for f in &self.fertilizers {
            let label = [f.n_no3, f.n_nh4, f.n_urea, f.p2o5, f.k2o, f.cao, f.mgo, f.fe];
            for v in label {
                range(&format!("Skład nawozu „{}” (%)", f.name), v, 0.0, 100.0)?;
            }
            if label.iter().sum::<f64>() > 105.0 {
                return Err(format!("Skład nawozu „{}” przekracza 100%", f.name));
            }
            range(&format!("Dawka nawozu „{}”", f.name), f.dose, 0.0, 2000.0)?;
            range(&format!("Gęstość nawozu „{}”", f.name), f.density, 0.5, 2.5)?;
            range(&format!("Częstość nawozu „{}”", f.name), f.every as f64, 1.0, 365.0)?;
            range(&format!("Czas uwalniania nawozu „{}”", f.name), f.release_days, 0.0, 730.0)?;
        }
        Ok(())
    }
}

// ── Simulation ──────────────────────────────────────────────────────────────

/// Order of nutrients in all arrays of this module
pub const NUTRIENTS: [&str; 6] = ["N", "P", "K", "Ca", "Mg", "Fe"];
pub const N: usize = 0;
pub const P: usize = 1;
pub const K: usize = 2;
pub const CA: usize = 3;
pub const MG: usize = 4;
pub const FE: usize = 5;

/// Concentrations in vegetative dry matter (mg/g): fully supplied, critical (growth
/// starts to suffer) and minimal (growth stops)
pub const TARGET: [f64; 6] = [36.0, 4.0, 38.0, 18.0, 6.0, 0.10];
pub const CRITICAL: [f64; 6] = [25.0, 2.5, 25.0, 9.0, 3.0, 0.05];
pub const MINIMAL: [f64; 6] = [10.0, 1.0, 9.0, 3.0, 1.0, 0.015];
/// Concentrations in fruit dry matter (mg/g); Ca is treated separately
const IN_FRUIT: [f64; 6] = [22.0, 3.5, 28.0, 0.0, 1.7, 0.05];
/// Fruit Ca (mg/g) below which the risk of blossom-end rot starts to rise
pub const FRUIT_CA_SAFE: f64 = 0.9;

/// Dissolved and exchangeable contents of the root zone (mg)
#[derive(Debug, Clone, Copy, Default)]
struct Salts {
    urea: f64,
    nh4: f64,
    no3: f64,
    p: f64,
    k: f64,
    ca: f64,
    mg: f64,
    na: f64,
}

impl Salts {
    fn combine(self, o: Salts, f: impl Fn(f64, f64) -> f64) -> Salts {
        Salts {
            urea: f(self.urea, o.urea),
            nh4: f(self.nh4, o.nh4),
            no3: f(self.no3, o.no3),
            p: f(self.p, o.p),
            k: f(self.k, o.k),
            ca: f(self.ca, o.ca),
            mg: f(self.mg, o.mg),
            na: f(self.na, o.na),
        }
    }

    fn add_scaled(&mut self, o: Salts, factor: f64) {
        *self = self.combine(o, |a, b| (a + b * factor).max(0.0));
    }

    /// Electrical conductivity (dS/m), ~1 per 11 meq/L of cations or anions. The two
    /// sums are equal in reality; the larger one is used because each misses some ions
    /// (sulfate and chloride here, H+ and exchanged bases there).
    fn ec(&self) -> f64 {
        let cations = self.nh4 / 14.0 + self.k / 39.1 + self.ca / 20.04 + self.mg / 12.15 + self.na / 23.0;
        let anions = self.no3 / 14.0 + self.p / 31.0;
        cations.max(anions) / 11.0
    }
}

/// State of the crop at the end of one day
#[derive(Debug, Clone, Serialize)]
pub struct Day {
    pub day: u32,
    /// Share of plant-available water left (0-1, above 1 = waterlogged)
    pub water: f64,
    /// Conductivity of the root solution at container capacity (dS/m = mS/cm)
    pub ec: f64,
    pub ph: f64,
    /// N, P, K, Ca, Mg, Fe in the root solution (mg/L)
    pub solution: [f64; 6],
    /// N, P, K, Mg in vegetative dry matter and Ca, Fe in the youngest leaves (mg/g).
    /// Ca and Fe cannot be moved out of old leaves, so new growth depends on current
    /// uptake and shows the deficiency first.
    pub tissue: [f64; 6],
    /// Growth factor of each nutrient (1 = sufficient)
    pub nutrient_factor: [f64; 6],
    pub water_factor: f64,
    pub salt_factor: f64,
    /// Water and nutrients that the living, aerated roots can take up, relative to what the
    /// leaves need
    pub root_factor: f64,
    pub roots: RootDay,
    /// The same as `water`, but averaged between morning and evening
    pub water_mean: f64,
    pub transpiration_l: f64,
    /// N, P, K, Ca, Mg, Fe taken up today (mg)
    pub uptake_mg: [f64; 6],
    pub leaf_area_m2: f64,
    pub vegetative_g: f64,
    pub fruit_dry_g: f64,
    pub fruit_fresh_g: f64,
    pub thermal_time: f64,
    pub flowering: bool,
    /// Ca imported by fruits formed today (mg/g), NaN-free: 0 before fruiting
    pub fruit_ca: f64,
    /// Share of fruits formed today at risk of blossom-end rot
    pub ber_risk: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct CropResult {
    pub days: Vec<Day>,
    pub dli: f64,
    pub vpd: f64,
    pub temperature_factor: f64,
    /// Share of flowers that set, and its night, day and light components
    pub fruit_set: f64,
    pub fruit_set_parts: [f64; 3],
    pub watered_l: f64,
    pub drained_l: f64,
    pub transpired_l: f64,
    /// Balance of N (mg): supplied by fertilizer, leached
    pub n_applied: f64,
    pub n_leached: f64,
    /// Base from water and net acid from N turnover (meq per L of medium)
    pub base_meq_l: f64,
    pub acid_meq_l: f64,
    /// Total uptake (g): N, P, K, Ca, Mg, Fe
    pub uptake_g: [f64; 6],
    pub waterlogged_days: u32,
    pub dry_days: u32,
    /// Mean share of fruits with blossom-end rot
    pub ber_share: f64,
    pub fruit_count: f64,
    /// Yield without the fruits lost to blossom-end rot (g fresh)
    pub healthy_yield_g: f64,
}

impl CropResult {
    pub fn last(&self) -> &Day {
        self.days.last().expect("at least one day is simulated")
    }

    /// Mean of a daily quantity over the last quarter of the period
    pub fn late_mean(&self, f: impl Fn(&Day) -> f64) -> f64 {
        let n = (self.days.len() / 4).max(1);
        self.days[self.days.len() - n..].iter().map(f).sum::<f64>() / n as f64
    }
}

/// 0 below `a`, rising to 1 at `b`, flat to `c`, falling to 0 at `d`
fn trapezoid(x: f64, a: f64, b: f64, c: f64, d: f64) -> f64 {
    if x < b {
        ((x - a) / (b - a)).clamp(0.0, 1.0)
    } else if x > c {
        ((d - x) / (d - c)).clamp(0.0, 1.0)
    } else {
        1.0
    }
}

/// 1 well below `half`, 0 well above it
fn falling(x: f64, half: f64, width: f64) -> f64 {
    1.0 / (1.0 + ((x - half) / width).exp())
}

fn saturation_vp(t: f64) -> f64 {
    0.6108 * (17.27 * t / (t + 237.3)).exp()
}

pub fn simulate(c: &Cultivation) -> CropResult {
    simulate_roots(c, &[]).0
}

/// Simulation with pictures of the root zone at the end of the days `at` (ascending)
pub fn simulate_roots(c: &Cultivation, at: &[u32]) -> (CropResult, Vec<RootView>) {
    let props = c.medium.kind.props();
    let traits = c.plant.kind.traits();
    let v = c.medium.volume_l;

    // Constant drivers
    let dli = c.light.dli();
    let t_mean = 0.6 * c.climate.t_day + 0.4 * c.climate.t_night;
    let temperature_factor = trapezoid(t_mean, 9.0, 20.0, 27.0, 38.0);
    let vpd = saturation_vp(c.climate.t_day) * (1.0 - c.climate.humidity / 100.0);
    // Makkink reference evapotranspiration (mm/day) corrected for air dryness
    let slope = 4098.0 * saturation_vp(c.climate.t_day) / (c.climate.t_day + 237.3).powi(2);
    let et0 = 0.65 * slope / (slope + 0.066) * c.light.radiation() / 2.45 * (0.5 + 0.4 * vpd).clamp(0.5, 1.8);
    // g dry matter per mol intercepted; 0.35 (= 1.6 g/MJ PAR) in full summer light
    let light_use = 0.5 / (1.0 + dli / 93.0);
    let set_parts = [
        trapezoid(c.climate.t_night, 10.0, 15.5, 21.5 + traits.heat, 27.0 + traits.heat),
        trapezoid(c.climate.t_day, 14.0, 20.0, 30.5 + traits.heat, 38.0 + traits.heat),
        trapezoid(dli, 3.0, 14.0, 90.0, 91.0),
    ];
    let fruit_set = set_parts.iter().product::<f64>();
    let rain_area = if c.medium.in_ground { c.plant.spacing_m2 } else { 0.012 * v.powf(2.0 / 3.0) };
    let rain = c.climate.rain_mm_week / 7.0 * rain_area;

    // Initial state
    let given = [c.medium.n, c.medium.p, c.medium.k, c.medium.ca, c.medium.mg];
    let content: Vec<f64> = (0..5).map(|i| given[i].unwrap_or(props.content[i]) * v).collect();
    let mut pool = Salts { no3: content[0], p: content[1], k: content[2], ca: content[3], mg: content[4], ..Salts::default() };
    let mut chelate = [0.0f64; 4]; // mg Fe by IronForm
    let mut slow: Vec<(usize, f64)> = vec![]; // (fertilizer, undissolved g)
    let mut ph = c.medium.ph;
    let (mut veg, mut tt) = match c.plant.start {
        StartStage::Seedling => (0.1, 100.0),
        StartStage::Transplant => (1.5, 450.0),
        StartStage::Flowering => (15.0, traits.flowering_tt),
    };
    let mut leaf_area = veg * 0.55 * SLA;
    let mut roots = Roots::new(&c.medium, c.plant.start, ROOT_SHARE * veg);
    let mut views = vec![];
    let (capacity, wilting) = (roots.soil.capacity(), roots.soil.at_wilting());
    let mut water = capacity;
    let mut plant: [f64; 6] = std::array::from_fn(|i| TARGET[i] * veg);
    let (mut young_ca, mut young_fe) = (TARGET[CA], TARGET[FE]);
    let mut fruit = 0.0;
    let (mut waterings, mut last_poured, mut ber_weighted) = (0u32, 0u32, 0.0);

    let mut r = CropResult {
        days: Vec::with_capacity(c.days as usize),
        dli,
        vpd,
        temperature_factor,
        fruit_set,
        fruit_set_parts: set_parts,
        watered_l: 0.0,
        drained_l: 0.0,
        transpired_l: 0.0,
        n_applied: 0.0,
        n_leached: 0.0,
        base_meq_l: 0.0,
        acid_meq_l: 0.0,
        uptake_g: [0.0; 6],
        waterlogged_days: 0,
        dry_days: 0,
        ber_share: 0.0,
        fruit_count: 0.0,
        healthy_yield_g: 0.0,
    };

    // Concentrations in the root solution (mg/L) at a given amount of water
    let dissolved = |s: &Salts, water: f64| {
        let at = |mass: f64, kd: f64| mass / (water + kd * v).max(0.01 * v);
        Salts {
            urea: at(s.urea, 0.0),
            nh4: at(s.nh4, props.kd[0]),
            no3: at(s.no3, 0.0),
            p: at(s.p, props.kd[1]),
            k: at(s.k, props.kd[2]),
            ca: at(s.ca, props.kd[3]),
            mg: at(s.mg, props.kd[4]),
            na: at(s.na, 0.3 * props.kd[2]),
        }
    };

    // Dissolved salt (EC × L)
    let salt_load = |s: &Salts| dissolved(s, capacity).ec() * capacity;
    roots.soil.match_salt(salt_load(&pool));

    for day in 1..=c.days {
        let mut base = 0.0; // meq of base added to the medium today
        let load = salt_load(&pool);

        // 1. Watering and fertilizing
        let available = roots.reachable();
        let poured = if c.irrigation.when_dry {
            // At least every 5 days, so that small plants get their feed as well
            if available < 0.5 || day == 1 || day - last_poured >= 5 {
                (capacity - water) * 1.05 + 0.08 * capacity
            } else {
                0.0
            }
        } else if (day - 1) % c.irrigation.every_days == 0 {
            c.irrigation.litres
        } else {
            0.0
        };
        if poured > 0.0 {
            waterings += 1;
            last_poured = day;
            pool.add_scaled(Salts { ca: c.water.ca, mg: c.water.mg, na: c.water.na, ..Salts::default() }, poured);
            base += c.water.alkalinity() * poured;
            r.watered_l += poured;
        }
        for (i, f) in c.fertilizers.iter().enumerate() {
            let grams = if f.per_litre {
                if poured > 0.0 && (waterings - 1) % f.every == 0 { f.dose * poured } else { 0.0 }
            } else if (day - 1) % f.every == 0 {
                f.dose
            } else {
                0.0
            } * f.density;
            if grams > 0.0 {
                slow.push((i, grams));
            }
        }
        for (i, left) in &mut slow {
            let f = &c.fertilizers[*i];
            // First-order release: 95% of the dose within `release_days`
            let dissolves = if f.release_days <= 1.0 { *left } else { *left * (1.0 - (-3.0 / f.release_days).exp()) };
            *left -= dissolves;
            let salts = f.salts(dissolves);
            r.n_applied += salts.urea + salts.nh4 + salts.no3;
            pool.add_scaled(salts, 1.0);
            chelate[f.fe_form as usize] += f.fe * dissolves * 10.0;
        }
        slow.retain(|(_, left)| *left > 1e-6);

        // 2. The medium fills from above. Drainage takes dissolved salts with it.
        water += poured + rain;
        let drained = roots.soil.pour(poured + rain, (salt_load(&pool) - load).max(0.0));
        if drained > 1e-12 {
            let lost = dissolved(&pool, water);
            pool.add_scaled(lost, -drained);
            for fe in &mut chelate {
                *fe *= 1.0 - drained / water;
            }
            r.n_leached += (lost.urea + lost.nh4 + lost.no3) * drained;
            r.drained_l += drained;
            water -= drained;
        }
        roots.soil.match_salt(salt_load(&pool));

        // 3. Nitrogen turnover in the medium and its acidity
        let warm = trapezoid(t_mean, 2.0, 28.0, 35.0, 50.0);
        let hydrolysed = pool.urea * (1.0 - (-0.4 * warm).exp());
        let nitrified = pool.nh4 * (1.0 - (-0.15 * warm * trapezoid(ph, 4.2, 6.0, 8.5, 9.5)).exp());
        pool.urea -= hydrolysed;
        pool.nh4 += hydrolysed - nitrified + props.mineralization * v * warm;
        pool.no3 += nitrified;
        let mut acid = (2.0 * nitrified - hydrolysed) / 14.0;

        // 4. Root environment
        let sol = dissolved(&pool, water);
        let sol_n = sol.nh4 + sol.no3 + 0.3 * sol.urea;
        let ec = dissolved(&pool, capacity).ec();
        roots.breathe(t_mean);
        // Standing water counts for the whole pot, otherwise what the roots can reach
        let whole = (water - wilting) / (capacity - wilting);
        let available = if whole > 1.0 { whole } else { roots.reachable() };
        let activity = roots.activity();
        let water_factor = (roots.reachable() / 0.45).clamp(0.0, 1.0);
        // Maas-Hoffman for pepper: ECe 1.5 dS/m, 14% per dS/m; pore water at
        // capacity is about twice as concentrated as the saturation extract
        let salt_factor = (1.0 - 0.07 * (roots.ec() - 3.0).max(0.0)).max(0.05);
        let waterlogged = water > capacity * 1.08;
        // Roots without oxygen or already dead take up nothing. A healthy plant has about
        // twice as many roots as its leaves need.
        let absorbing = (activity.iter().sum::<f64>() / (ROOT_NEED * leaf_area)).min(1.0);
        let root_factor = (absorbing * trapezoid(ph, 3.4, 5.0, 8.0, 10.0)).max(0.05);
        // Ca and Fe enter mainly through young roots. In onion a mature zone delivered a
        // third of the Ca of a young one (Cholewa & Peterson 2004).
        let young_uptake = 0.33 + 0.67 * roots.young_share();

        // 5. Potential growth and transpiration
        let cover = c.plant.spacing_m2 * (1.0 - (-0.6 * leaf_area / c.plant.spacing_m2).exp());
        let demand_l = et0 * cover * 1.2;
        let wanted = (demand_l * water_factor * salt_factor * root_factor).min((water - wilting).max(0.0));
        let transpiration = wanted - roots.soil.draw(wanted, &activity);
        water -= transpiration;
        // A small pot can run dry before the evening; growth stops with the water
        let wish = demand_l * water_factor * salt_factor * root_factor;
        let water_factor = water_factor * if wish > 0.0 { transpiration / wish } else { 1.0 };
        r.transpired_l += transpiration;

        let factors = |t: &[f64; 6]| -> [f64; 6] {
            std::array::from_fn(|i| ((t[i] - MINIMAL[i]) / (CRITICAL[i] - MINIMAL[i])).clamp(0.0, 1.0))
        };
        let mut before = plant.map(|x| x / veg);
        before[CA] = young_ca;
        before[FE] = young_fe;
        // Liebig: the scarcest nutrient limits
        let nutrition = factors(&before).into_iter().fold(1.0, f64::min);
        let growth = light_use * dli * cover * temperature_factor * water_factor * salt_factor * root_factor * nutrition;

        // 6. Partitioning. Flowers that drop leave their assimilates to the leaves.
        tt += (t_mean.min(30.0) - 10.0).max(0.0);
        let flowering = tt >= traits.flowering_tt;
        let lush = ((before[N] / TARGET[N] - 1.05) / 0.25).clamp(0.0, 1.0);
        let fruit_share =
            0.6 * ((tt - traits.flowering_tt) / 300.0).clamp(0.0, 1.0) * fruit_set * (1.0 - 0.4 * lush) * water_factor;
        let to_fruit = growth * fruit_share;
        let to_veg = growth - to_fruit;

        // 7. Nutrient uptake: what growth asks for, scaled by what the solution offers
        let acid_block = trapezoid(ph, 3.6, 5.4, 9.0, 10.0).max(0.2);
        let cold_p = ((t_mean - 8.0) / 8.0).clamp(0.2, 1.0);
        let offer = |conc: f64, km: f64| (1.3 * conc / (conc + km)).min(1.0);
        let supply_fe = {
            let l = capacity.max(0.1);
            let forms = [IronForm::Salt, IronForm::Edta, IronForm::Dtpa, IronForm::Eddha];
            let soluble: f64 = forms.iter().map(|&f| chelate[f as usize] / l * falling(ph, f.half_ph(), 0.15)).sum();
            let native = props.native_fe.0 * falling(ph, props.native_fe.1, 0.2);
            (native + offer(soluble, 0.15), soluble)
        };
        let supply = [
            offer(sol_n, 12.0),
            offer(sol.p, 0.15) * trapezoid(ph, 4.0, 5.5, 6.9, 9.0).max(0.2) * cold_p,
            offer(sol.k, 8.0 * (1.0 + sol.nh4 / 100.0)) * acid_block,
            1.0,
            offer(sol.mg, 5.0 * (1.0 + sol.k / 200.0 + sol.nh4 / 60.0 + sol.ca / 400.0)) * acid_block,
            supply_fe.0.min(1.0) * young_uptake,
        ];
        let mut taken = [0.0; 6];
        for i in [N, P, K, MG, FE] {
            // Luxury uptake of N and K from rich solutions
            let luxury = match i {
                N => 0.35 * ((sol_n - 180.0) / 200.0).clamp(0.0, 1.0),
                K => 0.35 * ((sol.k - 300.0) / 300.0).clamp(0.0, 1.0),
                _ => 0.0,
            };
            let target = TARGET[i] * (1.0 + luxury);
            let refill = 0.12 * (target * veg - plant[i]).max(0.0);
            let wanted = target * to_veg + IN_FRUIT[i] * to_fruit + refill;
            let stock = [pool.no3 + pool.nh4, pool.p, pool.k, 0.0, pool.mg, f64::INFINITY][i];
            taken[i] = (wanted * supply[i] * root_factor * salt_factor.sqrt()).min(0.5 * stock);
        }
        // Ca moves only with water: xylem sap concentration × transpiration
        let k_over_ca = sol.k / sol.ca.max(1.0);
        let sap_ca = 120.0 * sol.ca / (sol.ca + 120.0) * acid_block
            / (1.0 + 0.25 * (k_over_ca - 1.0).clamp(0.0, 6.0))
            / (1.0 + sol.nh4 / 80.0)
            * young_uptake;
        // (roots exclude a large excess)
        taken[CA] = (sap_ca * transpiration).min(0.5 * pool.ca).min(1.8 * TARGET[CA] * to_veg);

        let from_nh4 = taken[N] * pool.nh4 / (pool.nh4 + pool.no3).max(1e-9);
        let from_no3 = taken[N] - from_nh4;
        // NH4 uptake releases H+; NO3 uptake releases some OH-, the rest of its
        // charge being balanced by cations
        acid += (from_nh4 - 0.36 * from_no3) / 14.0;
        pool.add_scaled(Salts { nh4: from_nh4, no3: from_no3, p: taken[P], k: taken[K], ca: taken[CA], mg: taken[MG], ..Salts::default() }, -1.0);
        for fe in &mut chelate {
            *fe *= 0.96; // chelates break down in light and by microbes
        }

        // Fruits draw their share from the uptake and, if needed, from the leaves
        for i in 0..6 {
            r.uptake_g[i] += taken[i] / 1000.0;
            plant[i] = (plant[i] + taken[i] - IN_FRUIT[i] * to_fruit).max(0.0);
        }
        // Fruit Ca: xylem sap imported with growth water. Dry soil and very dry air
        // divert the sap to the leaves.
        let diversion = 1.0 - 0.35 * ((vpd - 1.6) / 1.6).clamp(0.0, 1.0);
        let fruit_ca = sap_ca * 0.018 * (0.3 + 0.7 * water_factor) * salt_factor * diversion;
        let ber_risk = if to_fruit > 0.0 { traits.ber * ((FRUIT_CA_SAFE - fruit_ca) / 0.45).clamp(0.0, 1.0) } else { 0.0 };
        ber_weighted += ber_risk * to_fruit;

        // Youngest tissue is renewed as the plant grows by about 15%
        let renewed = (to_veg / (0.15 * veg)).min(1.0);
        if to_veg > 1e-9 {
            young_ca += (taken[CA] / to_veg - young_ca) * renewed;
            young_fe += (taken[FE] / to_veg - young_fe) * renewed;
        }

        // 8. New dry matter; old leaves are shed
        veg += to_veg;
        fruit += to_fruit;
        // A plant short of water or roots invests more in roots, at the expense of leaves
        let root_share = ROOT_SHARE * (1.0 + 0.7 * (1.0 - absorbing) + 0.3 * (1.0 - water_factor)).min(1.75);
        leaf_area += to_veg * 0.5 * (1.0 - root_share) / (1.0 - ROOT_SHARE) * SLA - leaf_area * 0.004;
        roots.soil.settle();
        roots.soil.match_salt(salt_load(&pool));
        roots.grow(to_veg * root_share, to_veg * ROOT_SHARE, RootClimate { temperature: t_mean, ph, ca: sol.ca });

        // 9. pH: base from water minus acid from N turnover, against the buffer
        let neutralised = ((8.4 - ph) / 1.0).clamp(0.0, 1.0);
        let buffer = props.ph_buffer * v * if props.mineral && ph > 7.2 { 4.0 } else { 1.0 };
        ph = (ph + (base * neutralised - acid) / buffer).clamp(3.5, 8.6);
        r.base_meq_l += base * neutralised / v;
        r.acid_meq_l += acid / v;

        if waterlogged {
            r.waterlogged_days += 1;
        }
        if water_factor < 0.7 {
            r.dry_days += 1;
        }
        let mut t = plant.map(|x| x / veg);
        t[CA] = young_ca;
        t[FE] = young_fe;
        r.days.push(Day {
            day,
            water: (water - wilting) / (capacity - wilting),
            water_mean: available - 0.5 * transpiration / (capacity - wilting),
            ec,
            ph,
            solution: [sol_n, sol.p, sol.k, sol.ca, sol.mg, supply_fe.1],
            tissue: t,
            nutrient_factor: factors(&t),
            water_factor,
            salt_factor,
            root_factor,
            roots: roots.summary(),
            transpiration_l: transpiration,
            uptake_mg: taken,
            leaf_area_m2: leaf_area,
            vegetative_g: veg,
            fruit_dry_g: fruit,
            fruit_fresh_g: fruit / traits.fruit_dm,
            thermal_time: tt,
            flowering,
            fruit_ca: if to_fruit > 0.0 { fruit_ca } else { 0.0 },
            ber_risk,
        });
        if at.contains(&day) {
            views.push(roots.view());
        }
    }

    r.ber_share = if fruit > 0.0 { ber_weighted / fruit } else { 0.0 };
    r.fruit_count = fruit / traits.fruit_dm / traits.fruit_g;
    r.healthy_yield_g = fruit / traits.fruit_dm * (1.0 - r.ber_share);
    (r, views)
}

/// Share of new vegetative mass that goes into roots when nothing is lacking
const ROOT_SHARE: f64 = 0.2;
/// Active roots that cover the needs of the leaves (g per m² of leaf)
const ROOT_NEED: f64 = 7.0;
/// Specific leaf area (m²/g)
pub const SLA: f64 = 0.022;
