//! Turns a simulated crop into a diagnosis a grower can act on: what limits the
//! plant, why (with numbers), what it looks like, whether that agrees with what is
//! seen on the real plant, and which changes help most according to the model.
//!
//! User-facing texts are in Polish.

use crate::blade::{Case, Leaf};
use crate::canopy::Canopy;
use crate::crop::*;
use crate::crop_graph::{leaf_damage, root_damage, VISIBLE};
use crate::roots::{Harm, RootView};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Symptom {
    OldLeavesYellow,
    PurpleLeaves,
    OldLeafEdgesBurnt,
    OldLeavesInterveinal,
    YoungLeavesInterveinal,
    YoungLeavesDeformed,
    BlossomEndRot,
    FlowerDrop,
    Wilting,
    WiltingWetSoil,
    LeafTipBurnSaltCrust,
    DroughtScorch,
    Leggy,
    Stunted,
    LushNoFruit,
    BleachedPatches,
    RootsRotten,
    RootsDry,
    RootsBurnt,
    RootBound,
    RootsShallow,
}

impl Symptom {
    pub const ALL: [Symptom; 21] = [
        Symptom::OldLeavesYellow,
        Symptom::OldLeavesInterveinal,
        Symptom::OldLeafEdgesBurnt,
        Symptom::YoungLeavesInterveinal,
        Symptom::YoungLeavesDeformed,
        Symptom::PurpleLeaves,
        Symptom::BleachedPatches,
        Symptom::LeafTipBurnSaltCrust,
        Symptom::DroughtScorch,
        Symptom::Wilting,
        Symptom::WiltingWetSoil,
        Symptom::Stunted,
        Symptom::Leggy,
        Symptom::FlowerDrop,
        Symptom::LushNoFruit,
        Symptom::BlossomEndRot,
        Symptom::RootsRotten,
        Symptom::RootsDry,
        Symptom::RootsBurnt,
        Symptom::RootBound,
        Symptom::RootsShallow,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Symptom::OldLeavesYellow => "Stare (dolne) liście równomiernie żółkną",
            Symptom::OldLeavesInterveinal => "Stare liście żółkną między nerwami",
            Symptom::OldLeafEdgesBurnt => "Brzegi starych liści brązowieją i zasychają",
            Symptom::YoungLeavesInterveinal => "Młode liście żółte, nerwy zielone",
            Symptom::YoungLeavesDeformed => "Młode liście zniekształcone, z zasychającymi brzegami",
            Symptom::PurpleLeaves => "Fioletowe zabarwienie liści lub łodyg",
            Symptom::BleachedPatches => "Białe, papierowe plamy na liściach lub owocach",
            Symptom::LeafTipBurnSaltCrust => "Przypalone końcówki liści, biały nalot na podłożu",
            Symptom::DroughtScorch => "Zaschnięte końcówki i pola między nerwami po przesuszeniu",
            Symptom::Wilting => "Więdnięcie przy suchym podłożu",
            Symptom::WiltingWetSoil => "Więdnięcie mimo mokrego podłoża",
            Symptom::Stunted => "Zahamowany wzrost",
            Symptom::Leggy => "Roślina wyciągnięta, blada, wiotka",
            Symptom::FlowerDrop => "Opadanie kwiatów i zawiązków",
            Symptom::LushNoFruit => "Bujne, ciemnozielone liście, mało owoców",
            Symptom::BlossomEndRot => "Sucha, zapadnięta plama na czubku owocu",
            Symptom::RootsRotten => "Korzenie brązowe i miękkie, gniją",
            Symptom::RootsDry => "Korzenie suche i kruche",
            Symptom::RootsBurnt => "Korzenie rdzawe, z martwymi końcówkami",
            Symptom::RootBound => "Zbita bryła, korzenie krążą po ścianie doniczki",
            Symptom::RootsShallow => "Korzenie tylko w górnej części doniczki",
        }
    }

    /// Frequent causes the model does not simulate
    fn other_causes(self) -> &'static str {
        match self {
            Symptom::OldLeavesYellow => "naturalne starzenie się najniższych liści, choroby korzeni, wełnowce lub przędziorki",
            Symptom::OldLeavesInterveinal => "przędziorki, infekcje wirusowe",
            Symptom::OldLeafEdgesBurnt => "bakteryjna plamistość liści, oparzenie opryskiem",
            Symptom::YoungLeavesInterveinal => "niedobór manganu, cynku lub siarki, uszkodzone korzenie, wirusy mozaiki",
            Symptom::YoungLeavesDeformed => "mszyce, wciornastki, roztocza (różnopazurkowce), wirusy, niedobór boru, znoszony herbicyd",
            Symptom::PurpleLeaves => "cecha odmiany (antocyjany pod silnym światłem lub UV)",
            Symptom::BleachedPatches => "brak hartowania po wystawieniu na słońce, oprysk w pełnym słońcu",
            Symptom::LeafTipBurnSaltCrust => "chlorki lub fluor w wodzie, za mocny oprysk dolistny",
            Symptom::DroughtScorch => "gorący, suchy wiatr, uszkodzone korzenie",
            Symptom::Wilting => "zbyt mała bryła korzeniowa, bardzo suchy wiatr",
            Symptom::WiltingWetSoil => "fytoftoroza, fuzarioza lub werticilioza, larwy ziemiórek w korzeniach",
            Symptom::Stunted => "nicienie, wirusy, zbyt zimne podłoże po sadzeniu",
            Symptom::Leggy => "zbyt gęsta uprawa, za ciepło przy słabym świetle",
            Symptom::FlowerDrop => "brak zapylenia (powietrze stoi, brak owadów), wciornastki, częste przestawianie rośliny",
            Symptom::LushNoFruit => "zbyt młoda roślina, brak zapylenia",
            Symptom::BlossomEndRot => "oparzenie słoneczne owocu, antraknoza, uszkodzenie korzeni przy pieleniu",
            Symptom::RootsRotten => "fytoftoroza, pythium lub rizoktonioza, larwy ziemiórek",
            Symptom::RootsDry => "bryła, która po wyschnięciu odpycha wodę, przegrzana ciemna doniczka na słońcu",
            Symptom::RootsBurnt => "świeży obornik lub nierozłożony kompost, chlor lub środek chwastobójczy w podłożu",
            Symptom::RootBound => "roślina kupiona z przerośniętą bryłą",
            Symptom::RootsShallow => "zbita warstwa w podłożu, chłodne dno doniczki, młoda roślina",
        }
    }

    /// The shortage that alone gives this damage to a leaf, if it is a matter of tissue
    pub fn case(self) -> Option<Case> {
        Some(match self {
            Symptom::OldLeavesYellow => Case::Lack(N),
            Symptom::PurpleLeaves => Case::Lack(P),
            Symptom::OldLeafEdgesBurnt => Case::Lack(K),
            Symptom::YoungLeavesDeformed => Case::Lack(CA),
            Symptom::OldLeavesInterveinal => Case::Lack(MG),
            Symptom::YoungLeavesInterveinal => Case::Lack(FE),
            Symptom::LeafTipBurnSaltCrust => Case::Salt,
            Symptom::DroughtScorch => Case::Drought,
            _ => return None,
        })
    }

    /// Seen only when the plant is taken out of its pot
    pub fn on_roots(self) -> bool {
        matches!(self, Symptom::RootsRotten | Symptom::RootsDry | Symptom::RootsBurnt | Symptom::RootBound | Symptom::RootsShallow)
    }

    /// What happens in the leaf, for damage without a separate entry in the diagnosis
    fn direct_cause(self) -> &'static str {
        match self {
            Symptom::OldLeavesYellow => "roślina wycofuje azot z tych liści",
            Symptom::PurpleLeaves => "roślina wycofuje fosfor z tych liści",
            Symptom::OldLeafEdgesBurnt => "za mało potasu w tkance",
            Symptom::YoungLeavesDeformed => "za mało wapnia, gdy liść rósł",
            Symptom::OldLeavesInterveinal => "roślina wycofuje magnez z tych liści",
            Symptom::YoungLeavesInterveinal => "za mało żelaza, gdy liść rósł",
            Symptom::LeafTipBurnSaltCrust => "sól odkłada się tam, gdzie kończy się strumień wody",
            Symptom::WiltingWetSoil | Symptom::RootsRotten => "korzenie bez tlenu",
            Symptom::RootsDry => "podłoże wyschło tam, gdzie były korzenie",
            Symptom::RootsBurnt => "sól zebrała się przy korzeniach",
            Symptom::RootBound => "brak miejsca na nowe korzenie",
            Symptom::RootsShallow => "na dole jest za mało tlenu lub wody",
            _ => "przejściowy brak wody",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    Critical,
    Warning,
    Info,
}

#[derive(Debug, Clone, Serialize)]
pub struct Issue {
    pub code: &'static str,
    pub title: String,
    /// 0 (negligible) to 1 (plant fails)
    pub severity: f64,
    pub level: Level,
    /// First simulated day on which the problem shows
    pub from_day: Option<u32>,
    pub evidence: Vec<String>,
    pub symptoms: Vec<Symptom>,
    pub action: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct PredictedSymptom {
    pub symptom: Symptom,
    pub label: &'static str,
    pub strength: f64,
    pub cause: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Agreement {
    /// Seen and simulated
    Confirmed,
    /// Seen, but the model does not produce it from the given conditions
    Unexplained,
    /// Simulated clearly, but not reported
    NotSeen,
}

#[derive(Debug, Clone, Serialize)]
pub struct Comparison {
    pub symptom: Symptom,
    pub label: &'static str,
    pub agreement: Agreement,
    pub note: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Improvement {
    pub change: String,
    /// What the model expects with this change alone
    pub after: Outcome,
}

#[derive(Debug, Clone, Serialize)]
pub struct Outcome {
    pub healthy_yield_g: f64,
    pub biomass_g: f64,
    pub ber_share: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct SolutionInfo {
    pub name: String,
    /// N, P, K, Ca, Mg, Fe in mg/L of the ready solution
    pub ppm: [f64; 6],
}

#[derive(Debug, Clone, Serialize)]
pub struct Report {
    pub verdict: String,
    pub issues: Vec<Issue>,
    pub predicted: Vec<PredictedSymptom>,
    /// How many leaves carry several kinds of damage at once, and which
    pub overlap: Option<String>,
    pub comparison: Vec<Comparison>,
    /// Share of reported and clearly simulated symptoms on which both agree;
    /// `None` when no observations were given
    pub agreement: Option<f64>,
    /// Single changes, best first
    pub improvements: Vec<Improvement>,
    /// Combination of changes the model finds best, and its outcome
    pub plan: Vec<String>,
    pub now: Outcome,
    pub after_plan: Outcome,
    pub assumptions: Vec<String>,
    pub solutions: Vec<SolutionInfo>,
    pub water_alkalinity_meq: f64,
    pub water_hardness_dh: f64,
    pub result: CropResult,
}

/// Number with a decimal comma
fn num(x: f64, digits: usize) -> String {
    format!("{x:.digits$}").replace('.', ",")
}

fn percent(x: f64) -> String {
    format!("{:.0}%", x * 100.0)
}

struct Context<'a> {
    c: &'a Cultivation,
    r: &'a CropResult,
    issues: Vec<Issue>,
}

impl Context<'_> {
    fn add(
        &mut self,
        code: &'static str,
        title: impl Into<String>,
        severity: f64,
        from_day: Option<u32>,
        evidence: Vec<String>,
        symptoms: &[Symptom],
        action: impl Into<String>,
    ) {
        let severity = severity.clamp(0.0, 1.0);
        let level = match severity {
            s if s >= 0.5 => Level::Critical,
            s if s >= 0.15 => Level::Warning,
            _ => Level::Info,
        };
        self.issues.push(Issue {
            code,
            title: title.into(),
            severity,
            level,
            from_day,
            evidence,
            symptoms: symptoms.to_vec(),
            action: action.into(),
        });
    }

    fn first_day(&self, f: impl Fn(&Day) -> bool) -> Option<u32> {
        self.r.days.iter().find(|d| f(d)).map(|d| d.day)
    }

    fn light(&mut self) {
        let dli = self.r.dli;
        if dli < 15.0 {
            self.add(
                "low_light",
                "Za mało światła",
                (15.0 - dli) / 12.0,
                Some(1),
                vec![format!("Dzienna dawka światła (DLI) to {} mol/m². Papryka owocująca potrzebuje co najmniej 15, najlepiej ponad 20.", num(dli, 1))],
                &[Symptom::Leggy, Symptom::FlowerDrop, Symptom::Stunted],
                format!(
                    "Przestaw roślinę w jaśniejsze miejsce lub doświetl. Do 20 mol/m² brakuje {} mol, czyli lampa ok. {} µmol/m²/s przez 14 h.",
                    num(20.0 - dli, 0),
                    num((20.0 - dli) / 14.0 / 0.0036, 0)
                ),
            );
        } else if dli > 45.0 && self.c.climate.t_day > 32.0 {
            self.add(
                "sunscald",
                "Ryzyko oparzeń słonecznych",
                0.3,
                Some(1),
                vec![format!("DLI {} mol/m² przy {} °C w dzień.", num(dli, 0), num(self.c.climate.t_day, 0))],
                &[Symptom::BleachedPatches],
                "Cieniuj w południe siatką 20–30% i nie usuwaj liści osłaniających owoce.",
            );
        }
        if let Light::Lamp { hours, .. } = self.c.light {
            if hours > 18.0 {
                self.add(
                    "long_day",
                    "Za długi dzień",
                    0.15,
                    Some(1),
                    vec![format!("Lampa świeci {} h na dobę.", num(hours, 0))],
                    &[],
                    "Zostaw co najmniej 6–8 h ciemności; ciągłe światło pogarsza stan liści papryki. Model nie liczy tego efektu.",
                );
            }
        }
    }

    fn temperature(&mut self) {
        let c = self.c.climate;
        let [night, day, _] = self.r.fruit_set_parts;
        let set = night * day;
        if set < 0.85 {
            let hot = c.t_night > 20.0 || c.t_day > 30.0;
            let (code, title, action) = if hot {
                ("heat_set", "Upał ogranicza zawiązywanie owoców", "Cieniuj, wietrz i zraszaj otoczenie, w dzień celuj poniżej 30 °C, a w nocy w 16–21 °C. Kwiaty wrócą do normy po ochłodzeniu.")
            } else {
                ("cold_set", "Chłód ogranicza zawiązywanie owoców", "Trzymaj w nocy co najmniej 16 °C: osłoń roślinę, wnieś ją na noc lub sadź później.")
            };
            self.add(
                code,
                title,
                (1.0 - set) * 0.9,
                self.first_day(|d| d.flowering),
                vec![format!(
                    "Przy {} °C w dzień i {} °C w nocy zawiązuje się ok. {} kwiatów (optimum: dzień 20–30 °C, noc 16–21 °C).",
                    num(c.t_day, 0), num(c.t_night, 0), percent(set)
                )],
                &[Symptom::FlowerDrop],
                action,
            );
        }
        let growth = self.r.temperature_factor;
        if growth < 0.8 {
            let cold = c.t_day < 27.0;
            let mut symptoms = vec![Symptom::Stunted];
            if cold {
                symptoms.push(Symptom::PurpleLeaves);
            }
            self.add(
                "growth_temperature",
                if cold { "Za zimno na wzrost" } else { "Za gorąco na wzrost" },
                1.0 - growth,
                Some(1),
                vec![format!("Temperatura pozwala na {} normalnego tempa wzrostu.", percent(growth))],
                &symptoms,
                if cold { "Podnieś temperaturę do 22–27 °C w dzień; ogrzej podłoże, bo zimny korzeń słabo pobiera fosfor." } else { "Obniż temperaturę cieniowaniem i wietrzeniem." },
            );
        }
    }

    fn watering(&mut self) {
        let (c, r) = (self.c, self.r);
        let n = r.days.len() as f64;
        let peak = r.days.iter().map(|d| d.transpiration_l / d.water_factor.max(0.2)).fold(0.0, f64::max);
        let dry = r.dry_days as f64 / n;
        if dry > 0.05 {
            let loss = 1.0 - r.days.iter().map(|d| d.water_factor).sum::<f64>() / n;
            self.add(
                "drought",
                "Za mało wody",
                (loss * 1.6).max(dry * 0.5),
                self.first_day(|d| d.water_factor < 0.7),
                vec![
                    format!("Roślinie brakuje wody przez {} z {} dni.", r.dry_days, r.days.len()),
                    format!("Pod koniec okresu zdrowa roślina zużywa ok. {} l dziennie.", num(peak, 1)),
                ],
                &[Symptom::Wilting, Symptom::DroughtScorch, Symptom::Stunted, Symptom::FlowerDrop, Symptom::RootsDry],
                format!(
                    "Podlewaj tak, by dostarczyć ok. {} l dziennie w szczycie sezonu, aż trochę wody wycieknie dołem. Podlewaj, gdy zużyta jest połowa wody z podłoża. W pojemniku {} l podlewanie częściej niż raz dziennie oznacza za małą doniczkę.",
                    num(peak * 1.15, 1), num(c.medium.volume_l, 0)
                ),
            );
        }
        let wet = r.waterlogged_days as f64 / n;
        if wet > 0.1 {
            self.add(
                "waterlogging",
                "Podłoże zalane, korzenie bez tlenu",
                0.3 + 0.7 * wet,
                self.first_day(|d| d.water > 1.05),
                vec![
                    format!("Woda stoi w podłożu przez {} z {} dni.", r.waterlogged_days, r.days.len()),
                    format!("Brak tlenu zabił {} korzeni.", percent(r.last().roots.dead[Harm::Suffocation as usize])),
                ],
                &[Symptom::WiltingWetSoil, Symptom::RootsRotten, Symptom::RootsShallow, Symptom::Stunted, Symptom::OldLeavesYellow],
                "Zrób otwory odpływowe, wylewaj wodę z podstawki i podlewaj dopiero, gdy wierzch podłoża przeschnie na 2–3 cm.",
            );
        }
        if c.medium.drains && r.watered_l > 0.0 && r.drained_l / r.watered_l > 0.45 {
            let lost = r.n_leached / (r.n_applied + 1.0);
            self.add(
                "leaching",
                "Podlewasz za dużo naraz",
                0.15,
                Some(1),
                vec![format!("{} wody przelatuje przez podłoże i zabiera azot (ok. {} g, {} podanego).", percent(r.drained_l / r.watered_l), num(r.n_leached / 1000.0, 1), percent(lost.min(1.0)))],
                &[],
                "Wystarczy odpływ 10–20%. Zmniejsz porcję albo podlewaj rzadziej.",
            );
        }
    }

    /// Problems of the root zone that the balance of the whole pot does not show
    fn root_zone(&mut self) {
        let (c, r) = (self.c, self.r);
        let n = r.days.len() as f64;
        let roots = &r.last().roots;
        let mineral = c.medium.kind.props().mineral;
        let suffocated = roots.dead[Harm::Suffocation as usize];
        let airless = r.days.iter().filter(|d| d.roots.oxygen_min < 2.0).count();
        if r.waterlogged_days as f64 / n <= 0.1 && (suffocated > 0.05 || airless as f64 > 0.3 * n) && !c.medium.in_ground {
            let loss = 1.0 - r.late_mean(|d| d.root_factor);
            self.add(
                "airless_roots",
                if mineral { "Ziemia w doniczce nie przepuszcza powietrza" } else { "Dno doniczki bez tlenu" },
                (0.15 + suffocated + loss).min(0.9),
                self.first_day(|d| d.roots.oxygen_min < 2.0),
                vec![
                    format!("Przez {airless} z {} dni w najgorszej warstwie było mniej niż 2 kPa tlenu (w powietrzu jest 21).", r.days.len()),
                    format!("Brak tlenu zabił {} korzeni, a w dolnej połowie doniczki rośnie {} żywych.", percent(suffocated), percent(roots.lower_half)),
                ],
                &[Symptom::RootsRotten, Symptom::RootsShallow, Symptom::WiltingWetSoil, Symptom::Stunted],
                if mineral {
                    "Przesadź do podłoża doniczkowego (torf lub kokos z 20–30% perlitu). Ziemia ogrodowa w doniczce trzyma przy dnie wodę, której nie oddaje grawitacyjnie. Drenaż z kamyków tego nie zmieni, wyższa doniczka pomaga."
                } else {
                    "Daj luźniejsze podłoże (20–30% perlitu) lub większą doniczkę i podlewaj dopiero, gdy wierzch przeschnie."
                },
            );
        }
        let dry_bottom = r.days.iter().filter(|d| d.roots.water_bottom < 0.1 && d.roots.water_top > d.roots.water_bottom).count();
        if !c.irrigation.when_dry && dry_bottom as f64 > 0.2 * n && !c.medium.in_ground {
            let depth = Symptom::RootsShallow;
            self.add(
                "shallow_watering",
                "Woda nie dociera na dno doniczki",
                0.2 + 0.4 * dry_bottom as f64 / n,
                self.first_day(|d| d.roots.water_bottom < 0.1),
                vec![format!("Dolna część podłoża jest sucha przez {dry_bottom} z {} dni, choć wierzch bywa mokry. Przesuszenie zabiło {} korzeni.", r.days.len(), percent(roots.dead[Harm::Drought as usize]))],
                &[Symptom::RootsDry, depth],
                "Podlewaj rzadziej, ale tyle, by woda przesiąkła całą bryłę i lekko wyciekła dołem. Mocno wyschniętą bryłę zanurz na 20–30 minut w wodzie.",
            );
        }
        if let Some(d) = root_damage(roots, c.medium.in_ground).iter().find(|d| d.symptom == Symptom::RootBound) {
            let missing = 1.0 - r.late_mean(|d| d.roots.young);
            self.add(
                "root_bound",
                "Doniczka jest za mała dla korzeni",
                (0.25 + 0.6 * missing) * d.strength.max(0.6),
                self.first_day(|d| d.roots.density > 1.5),
                vec![
                    format!("W litrze podłoża jest {} g suchych korzeni, a {} z nich biegnie przy ścianie lub dnie.", num(roots.density, 1), percent(roots.at_wall)),
                    format!("Młodych korzeni, które pobierają wapń i żelazo, jest o {} mniej, niż potrzebuje taka roślina.", percent(missing)),
                ],
                &[Symptom::RootBound, Symptom::Stunted],
                format!("Przesadź do doniczki ok. {} l i rozluźnij krążące korzenie na obwodzie bryły.", num((c.medium.volume_l * 2.0).max(5.0), 0)),
            );
        }
    }

    fn ph_and_salinity(&mut self) {
        let (c, r) = (self.c, self.r);
        let last = r.last();
        let alkalinity = c.water.alkalinity();
        let drift = format!("Podłoże zmienia pH z {} na {}.", num(c.medium.ph, 1), num(last.ph, 1));
        if last.ph > 6.8 && !(c.medium.kind.props().mineral && last.ph < 7.4) {
            self.add(
                "high_ph",
                "Podłoże zbyt zasadowe",
                (last.ph - 6.6) / 1.8,
                self.first_day(|d| d.ph > 6.8),
                vec![
                    drift,
                    format!(
                        "Woda wnosi {} meq/l zasadowości (HCO₃). Bezpiecznie jest do ok. 2 meq/l. To zasadowość, a nie samo pH wody, zmienia pH podłoża.",
                        num(alkalinity, 1)
                    ),
                ],
                &[Symptom::YoungLeavesInterveinal],
                format!(
                    "{}Żelazo podawaj jako chelat EDDHA (działa do pH ok. 9), nie EDTA.",
                    if alkalinity > 1.5 {
                        "Zakwaszaj wodę do pH ok. 5,8 (kwasem do nawadniania: azotowym, fosforowym lub siarkowym) albo mieszaj ją z deszczówką. Kwasek cytrynowy działa krótko, bo rozkładają go mikroby. "
                    } else {
                        "Obniż pH podłoża siarką ogrodniczą lub nawozem z azotem amonowym. "
                    }
                ),
            );
        } else if last.ph < 5.3 {
            self.add(
                "low_ph",
                "Podłoże zbyt kwaśne",
                (5.5 - last.ph) / 1.5,
                self.first_day(|d| d.ph < 5.3),
                vec![
                    drift,
                    format!("Przemiany azotu amonowego i mocznika dały {} meq kwasu na litr podłoża, woda oddała {} meq zasad.", num(r.acid_meq_l, 0), num(r.base_meq_l, 0)),
                ],
                &[Symptom::Stunted, Symptom::OldLeavesInterveinal, Symptom::RootsBurnt],
                "Dodaj dolomit (2–3 g na litr podłoża) i przejdź na nawóz z azotem głównie azotanowym.",
            );
        }
        let ec = r.late_mean(|d| d.ec);
        if ec > 3.0 {
            self.add(
                "salinity",
                "Zasolenie podłoża (przenawożenie)",
                (0.07 * (ec - 3.0)).max(0.15),
                self.first_day(|d| d.ec > 3.0),
                vec![format!("Roztwór w podłożu ma EC ok. {} mS/cm; powyżej 3 papryka traci ok. 7% plonu na każdą jednostkę.", num(ec, 1))],
                &[Symptom::LeafTipBurnSaltCrust, Symptom::RootsBurnt, Symptom::Stunted, Symptom::Wilting],
                "Przelej podłoże wodą bez nawozu (2–3 objętości doniczki), a potem zmniejsz dawkę lub nawoź rzadziej.",
            );
        }
        if c.water.na > 70.0 {
            self.add(
                "sodium",
                "Dużo sodu w wodzie",
                ((c.water.na - 70.0) / 400.0).max(0.1),
                Some(1),
                vec![format!("Woda zawiera {} mg/l Na. Do upraw w pojemnikach zaleca się poniżej 70.", num(c.water.na, 0))],
                &[Symptom::LeafTipBurnSaltCrust],
                "Mieszaj wodę z deszczówką lub wodą z odwróconej osmozy. Nie używaj wody ze zmiękczacza jonowymiennego.",
            );
        }
    }

    fn nutrients(&mut self) {
        let (c, r) = (self.c, self.r);
        let last = r.last();
        let names = ["azotu", "fosforu", "potasu", "wapnia", "magnezu", "żelaza"];
        let codes = ["n_deficiency", "p_deficiency", "k_deficiency", "ca_deficiency", "mg_deficiency", "fe_deficiency"];
        let symptoms: [&[Symptom]; 6] = [
            &[Symptom::OldLeavesYellow, Symptom::Stunted],
            &[Symptom::PurpleLeaves, Symptom::Stunted],
            &[Symptom::OldLeafEdgesBurnt],
            &[Symptom::YoungLeavesDeformed],
            &[Symptom::OldLeavesInterveinal],
            &[Symptom::YoungLeavesInterveinal],
        ];
        for i in 0..6 {
            let factor = r.late_mean(|d| d.nutrient_factor[i]);
            if factor > 0.93 {
                continue;
            }
            let solution = r.late_mean(|d| d.solution[i]);
            let tissue = r.late_mean(|d| d.tissue[i]);
            // mg/g → % (or ppm for iron)
            let content = if i == FE {
                format!("{} ppm (wystarcza {} ppm)", num(tissue * 1000.0, 0), num(CRITICAL[i] * 1000.0, 0))
            } else {
                format!("{}% (wystarcza {}%)", num(tissue / 10.0, 2), num(CRITICAL[i] / 10.0, 1))
            };
            let place = if i == CA || i == FE { "w najmłodszych liściach" } else { "w suchej masie rośliny" };
            let mut evidence = vec![format!("Zawartość {} {place}: {content}.", names[i])];
            if i == FE {
                evidence.push(format!("Rozpuszczalnego żelaza w podłożu: {} mg/l przy pH {}.", num(solution, 2), num(last.ph, 1)));
            } else {
                evidence.push(format!("W roztworze glebowym: {} mg/l {}.", num(solution, 1), NUTRIENTS[i]));
            }
            // Ca and Fe come in through young roots only
            let young = r.late_mean(|d| d.roots.young);
            if (i == CA || i == FE) && young < 0.7 {
                evidence.push(format!("Młodych korzeni, które pobierają ten składnik, jest o {} za mało.", percent(1.0 - young)));
            }
            let ph = last.ph;
            let action = match i {
                N => "Zwiększ dawkę lub częstość nawozu z azotem azotanowym; efekt widać po 1–2 tygodniach. Najniższych liści nie da się już uratować.".to_string(),
                P if ph > 7.0 || ph < 5.3 => format!("Fosfor jest w podłożu, ale przy pH {} jest słabo dostępny. Najpierw popraw pH.", num(ph, 1)),
                P if c.climate.t_night < 13.0 => "Zimne korzenie słabo pobierają fosfor. Najpierw podnieś temperaturę podłoża powyżej 16 °C.".to_string(),
                P => "Podaj nawóz z fosforem, np. fosforan monopotasowy 0,2 g/l przez 2–3 podlewania.".to_string(),
                K => "Użyj nawozu o większej zawartości potasu niż azotu (np. 6-12-36), szczególnie po zawiązaniu owoców.".to_string(),
                CA if solution < 60.0 => "Dodaj wapń: saletra wapniowa 0,5–0,8 g/l, w osobnym podlewaniu niż nawozy z fosforanami i siarczanami.".to_string(),
                CA => format!("Wapnia w podłożu jest {} mg/l, więc problemem jest jego transport. Zadbaj o równą wilgotność, ruch powietrza i ogranicz azot amonowy oraz nadmiar potasu.", num(solution, 0)),
                MG => "Podaj siarczan magnezu 0,5–1 g/l co 2–3 podlewania i nie przesadzaj z potasem, który blokuje pobieranie magnezu.".to_string(),
                _ if ph > 6.5 => "Żelazo strąca się przy tym pH. Podaj chelat EDDHA (ok. 0,02–0,03 g/l) i obniżaj pH podłoża.".to_string(),
                _ => "Podaj nawóz z mikroelementami; żelazo jako chelat DTPA lub EDDHA.".to_string(),
            };
            let first = self.first_day(|d| d.nutrient_factor[i] < 0.85);
            self.add(codes[i], format!("Niedobór {}", names[i]), 0.1 + (1.0 - factor), first, evidence, symptoms[i], action);
        }

        let n_status = r.late_mean(|d| d.tissue[N]);
        if n_status > 41.0 && last.solution[N] > 200.0 {
            self.add(
                "n_excess",
                "Nadmiar azotu",
                (n_status - 40.0) / 20.0,
                self.first_day(|d| d.tissue[N] > 41.0),
                vec![format!("W roztworze glebowym jest {} mg/l N, a w roślinie {}% (dość jest 3–4%).", num(last.solution[N], 0), num(n_status / 10.0, 1))],
                &[Symptom::LushNoFruit],
                "Zmniejsz dawkę azotu, a od kwitnienia używaj nawozu o przewadze potasu.",
            );
        }
    }

    fn blossom_end_rot(&mut self) {
        let (c, r) = (self.c, self.r);
        if r.ber_share < 0.08 {
            return;
        }
        let fruiting: Vec<&Day> = r.days.iter().filter(|d| d.fruit_ca > 0.0).collect();
        let mean = |f: &dyn Fn(&Day) -> f64| fruiting.iter().map(|d| f(d)).sum::<f64>() / fruiting.len() as f64;
        let ca = mean(&|d| d.solution[CA]);
        let k = mean(&|d| d.solution[K]);
        let water = mean(&|d| d.water_factor);
        let ec = mean(&|d| d.ec);
        let nh4_share = {
            let (a, t) = c.fertilizers.iter().fold((0.0, 0.0), |(a, t), f| (a + (f.n_nh4 + f.n_urea) * f.dose, t + f.total_n() * f.dose));
            if t > 0.0 { a / t } else { 0.0 }
        };
        let mut why = vec![];
        let mut fixes = vec![];
        if ca < 80.0 {
            why.push(format!("mało wapnia w podłożu ({} mg/l, dobrze jest powyżej 100)", num(ca, 0)));
            fixes.push("dodaj saletrę wapniową 0,5–0,8 g/l (osobno od fosforanów i siarczanów)");
        }
        if water < 0.9 {
            why.push("okresowe przesuszenie, które zatrzymuje dopływ wapnia do owocu".into());
            fixes.push("utrzymuj równą wilgotność podłoża");
        }
        if k > 1.5 * ca {
            why.push(format!("nadmiar potasu względem wapnia (K {} : Ca {} mg/l)", num(k, 0), num(ca, 0)));
            fixes.push("zmniejsz dawkę potasu");
        }
        if nh4_share > 0.4 {
            why.push(format!("{} azotu w nawozie to forma amonowa i mocznik, a NH₄ konkuruje z wapniem", percent(nh4_share)));
            fixes.push("przejdź na azot azotanowy");
        }
        if ec > 3.0 {
            why.push(format!("zasolenie (EC {} mS/cm) utrudnia pobieranie wody z wapniem", num(ec, 1)));
            fixes.push("przepłucz podłoże");
        }
        if r.vpd > 1.8 {
            why.push(format!("bardzo suche powietrze (VPD {} kPa) kieruje wapń do liści zamiast do owoców", num(r.vpd, 1)));
            fixes.push("cieniuj i podnieś wilgotność powietrza");
        }
        let young = mean(&|d| d.roots.young);
        if young < 0.7 {
            why.push(format!("za mało młodych korzeni (o {} mniej niż trzeba), a wapń wchodzi głównie nimi", percent(1.0 - young)));
            fixes.push("popraw warunki korzeni");
        }
        let ph = r.late_mean(|d| d.ph);
        if ph < 5.2 {
            why.push(format!("kwaśne podłoże (pH {}) hamuje pobieranie wapnia", num(ph, 1)));
            fixes.push("podnieś pH dolomitem");
        }
        let mut evidence = vec![format!(
            "Do owoców dociera średnio {} mg Ca na g suchej masy; ryzyko rośnie poniżej ok. {} (próg przyjęty w modelu, w literaturze nie ma ostrej granicy).",
            num(mean(&|d| d.fruit_ca), 2), num(FRUIT_CA_SAFE, 1)
        )];
        if !why.is_empty() {
            evidence.push(format!("Przyczyny: {}.", why.join("; ")));
        }
        let action = if fixes.is_empty() {
            "Utrzymuj równą wilgotność i nie zwiększaj nawożenia w czasie szybkiego wzrostu owoców.".to_string()
        } else {
            format!("Zrób po kolei: {}. Porażone owoce usuń, nowe będą zdrowe. Opryski wapniem działają słabo.", fixes.join(", "))
        };
        self.add(
            "blossom_end_rot",
            format!("Sucha zgnilizna wierzchołkowa: zagrożone ok. {} owoców", percent(r.ber_share)),
            0.2 + 0.8 * r.ber_share,
            self.first_day(|d| d.ber_risk > 0.1),
            evidence,
            &[Symptom::BlossomEndRot],
            action,
        );
    }

    /// Fertilizers that must not meet in one solution
    fn mixing(&mut self) {
        let f = &self.c.fertilizers;
        let in_water = |x: &&Fertilizer| x.per_litre && x.dose > 0.0;
        // 15-5-15 type blends hold a little Ca and P in balance; concentrated Ca is the problem
        let calcium = f.iter().filter(in_water).find(|x| x.cao > 10.0);
        let partner = f.iter().filter(in_water).find(|x| x.cao <= 10.0 && (x.sulfate || x.p2o5 > 3.0));
        if let (Some(a), Some(b)) = (calcium, partner) {
            let salt = if b.sulfate { "gips (siarczan wapnia)" } else { "fosforan wapnia" };
            self.add(
                "precipitation",
                "Tych nawozów nie mieszaj w jednej konewce",
                0.12,
                None,
                vec![format!("„{}” z „{}” w stężonym roztworze strąca {salt}; oba składniki przestają być dostępne. Symulacja zakłada, że podajesz je osobno.", a.name, b.name)],
                &[],
                "Podawaj je na zmianę, w osobnych podlewaniach.",
            );
        }
    }
}

fn assumptions(c: &Cultivation) -> Vec<String> {
    let mut a = vec![];
    a.push("Progi obumierania korzeni są dobrane, bo dla papryki brakuje pomiarów. Grzybów i lęgniowców (np. Pythium) model nie liczy, a w mokrym podłożu zwykle przyspieszają gnicie.".into());
    if c.water.hco3.is_none() {
        a.push(format!(
            "Nie podano HCO₃ w wodzie, przyjęto {} mg/l na podstawie twardości. To najważniejsza liczba dla pH podłoża: znajdziesz ją w analizie wodociągów jako zasadowość lub wodorowęglany.",
            num(c.water.bicarbonate(), 0)
        ));
    }
    let m = &c.medium;
    let missing: Vec<&str> = [("N", m.n), ("P", m.p), ("K", m.k), ("Ca", m.ca), ("Mg", m.mg)]
        .iter()
        .filter(|(_, v)| v.is_none())
        .map(|(n, _)| *n)
        .collect();
    if !missing.is_empty() {
        a.push(format!("Zawartość {} w podłożu przyjęto jako typową dla tego rodzaju. Wynik badania ziemi poprawi diagnozę.", missing.join(", ")));
    }
    if matches!(c.light, Light::Sun { .. }) {
        a.push("Dawkę światła oszacowano z godzin słońca, miesiąca i szerokości geograficznej (±25%).".into());
    }
    if c.water.ph < 6.0 && c.water.bicarbonate() > 120.0 {
        a.push("pH wody poniżej 6 przy tylu wodorowęglanach jest możliwe tylko po zakwaszeniu. Tak to policzono.".into());
    }
    a.push("Model nie widzi chorób, szkodników, wirusów, zapylenia ani niedoboru B, Mn, Zn i S.".into());
    a
}

/// Value of a crop for ranking changes: healthy fruit first, but a bigger plant also
/// counts, so that young plants can be compared as well
fn score(r: &CropResult) -> f64 {
    r.last().fruit_dry_g * (1.0 - r.ber_share) + 0.4 * r.last().vegetative_g
}

fn outcome(r: &CropResult) -> Outcome {
    Outcome {
        healthy_yield_g: r.healthy_yield_g,
        biomass_g: r.last().vegetative_g + r.last().fruit_dry_g,
        ber_share: r.ber_share,
    }
}

/// Changes worth testing for this crop: (group, description, changed cultivation).
/// At most one change per group goes into a plan.
fn levers(c: &Cultivation, r: &CropResult) -> Vec<(&'static str, String, Cultivation)> {
    let mut out = vec![];
    let mut try_change = |group: &'static str, text: String, f: &dyn Fn(&mut Cultivation)| {
        let mut n = c.clone();
        f(&mut n);
        if n != *c {
            out.push((group, text, n));
        }
    };
    let cat = catalog();
    if r.dli < 22.0 {
        try_change("light", "Więcej światła: DLI 25 mol/m² dziennie".into(), &|n| n.light = Light::Dli { dli: 25.0 });
    }
    let (day, night) = (c.climate.t_day.clamp(22.0, 28.0), c.climate.t_night.clamp(16.0, 20.0));
    if (day - c.climate.t_day).abs() > 1.0 || (night - c.climate.t_night).abs() > 1.0 {
        try_change("temperature", format!("Temperatura {} °C w dzień i {} °C w nocy", num(day, 0), num(night, 0)), &|n| {
            n.climate.t_day = day;
            n.climate.t_night = night;
        });
    }
    if !c.irrigation.when_dry {
        try_change("water", "Podlewanie do lekkiego odpływu, gdy zużyta jest połowa wody z podłoża".into(), &|n| n.irrigation.when_dry = true);
    }
    if c.medium.kind.props().mineral && !c.medium.in_ground {
        try_change("medium", "Podłoże doniczkowe zamiast ziemi ogrodowej".into(), &|n| {
            n.medium = Medium { kind: MediumKind::Peat, ph: 6.0, n: None, p: None, k: None, ca: None, mg: None, ..n.medium }
        });
    }
    if !c.medium.drains {
        try_change("drainage", "Odpływ w doniczce, pusta podstawka".into(), &|n| n.medium.drains = true);
    }
    if !c.medium.in_ground && c.medium.volume_l < 25.0 {
        let bigger = (c.medium.volume_l * 2.0).min(30.0);
        try_change("pot", format!("Większa doniczka: {} l", num(bigger, 0)), &|n| n.medium.volume_l = bigger);
    }
    let ph = r.last().ph;
    if ph > 6.5 && c.water.alkalinity() > 1.0 {
        try_change("ph", "Zakwaszanie wody do pH 5,8".into(), &|n| n.water.ph = 5.8);
    }
    if ph < 5.5 || c.medium.ph < 5.5 {
        try_change("ph", "Dolomit: podłoże o pH 6,3 na starcie".into(), &|n| n.medium.ph = 6.3);
    }
    let feeds = c.fertilizers.iter().any(|f| f.dose > 0.0);
    if feeds {
        for x in [0.25, 0.5, 1.5, 2.0, 3.0] {
            try_change("dose", format!("Dawka nawozów × {}", num(x, 2).trim_end_matches('0').trim_end_matches(',')), &|n| {
                n.fertilizers.iter_mut().for_each(|f| f.dose *= x)
            });
        }
        let (reduced, total) = c.fertilizers.iter().fold((0.0, 0.0), |(a, t), f| (a + (f.n_nh4 + f.n_urea) * f.dose, t + f.total_n() * f.dose));
        if reduced > 0.4 * total && total > 0.0 {
            try_change("nitrogen", "Ten sam azot, ale w formie azotanowej (np. 15-5-15 + Ca)".into(), &|n| {
                for f in &mut n.fertilizers {
                    if f.n_nh4 + f.n_urea > 0.4 * f.total_n() {
                        let dose = f.dose * f.density * f.total_n() / cat[0].total_n();
                        let (every, per_litre) = (f.every, f.per_litre);
                        *f = Fertilizer { dose, every, per_litre, ..cat[0].clone() };
                    }
                }
            });
        }
    } else {
        try_change("dose", "Nawóz 15-5-15 + Ca + Mg, 1 g/l co drugie podlewanie".into(), &|n| {
            n.fertilizers = vec![Fertilizer { dose: 1.0, every: 2, ..cat[0].clone() }]
        });
    }
    if c.fertilizers.len() < 8 {
        let mut add = |group: &'static str, text: &str, i: usize, dose: f64, every: u32| {
            try_change(group, text.into(), &|n| n.fertilizers.push(Fertilizer { dose, every, ..cat[i].clone() }));
        };
        add("calcium", "Dodatkowo saletra wapniowa 0,6 g/l co drugie podlewanie", 5, 0.6, 2);
        add("potassium", "Dodatkowo NPK 6-12-36 0,5 g/l co drugie podlewanie", 2, 0.5, 2);
        add("potassium", "Dodatkowo saletra potasowa 0,5 g/l co drugie podlewanie", 6, 0.5, 2);
        add("phosphorus", "Dodatkowo fosforan monopotasowy 0,2 g/l co trzecie podlewanie", 7, 0.2, 3);
        add("magnesium", "Dodatkowo siarczan magnezu 0,5 g/l co trzecie podlewanie", 8, 0.5, 3);
        add("iron", "Dodatkowo chelat żelaza EDDHA 0,02 g/l co trzecie podlewanie", 12, 0.02, 3);
    }
    out
}

fn improvements(c: &Cultivation, base: &CropResult) -> Vec<Improvement> {
    let mut best: Vec<(&str, f64, Improvement)> = vec![];
    for (group, change, n) in levers(c, base) {
        let r = simulate(&n);
        let gain = score(&r) / score(base) - 1.0;
        if gain < 0.02 {
            continue;
        }
        let item = Improvement { change, after: outcome(&r) };
        match best.iter_mut().find(|b| b.0 == group) {
            Some(b) if b.1 >= gain => {}
            Some(b) => *b = (group, gain, item),
            None => best.push((group, gain, item)),
        }
    }
    best.sort_by(|a, b| b.1.total_cmp(&a.1));
    best.into_iter().map(|b| b.2).collect()
}

/// Greedy search for a combination of changes: add the best one until the gain is small.
fn plan(c: &Cultivation, base: &CropResult) -> (Vec<String>, Outcome) {
    let (mut current, mut result) = (c.clone(), base.clone());
    let (mut steps, mut used): (Vec<String>, Vec<&str>) = (vec![], vec![]);
    while steps.len() < 5 {
        let best = levers(&current, &result)
            .into_iter()
            .filter(|(group, ..)| !used.contains(group))
            .map(|(group, text, n)| {
                let r = simulate(&n);
                (score(&r), group, text, n, r)
            })
            .max_by(|a, b| a.0.total_cmp(&b.0));
        match best {
            Some((s, group, text, n, r)) if s > score(&result) * 1.04 => {
                used.push(group);
                steps.push(text);
                current = n;
                result = r;
            }
            _ => break,
        }
    }
    (steps, outcome(&result))
}

/// A simulated symptom this strong should be noticed on a real plant
const OBVIOUS: f64 = 0.4;

fn compare(observed: &[Symptom], predicted: &[PredictedSymptom]) -> (Vec<Comparison>, Option<f64>) {
    if observed.is_empty() {
        return (vec![], None);
    }
    let find = |s: Symptom| predicted.iter().find(|p| p.symptom == s && p.strength >= VISIBLE);
    let mut out: Vec<Comparison> = vec![];
    for &s in observed {
        if out.iter().any(|c| c.symptom == s) {
            continue;
        }
        let (agreement, note) = match find(s) {
            Some(p) => (Agreement::Confirmed, format!("Symulacja daje ten sam objaw. Według modelu przyczyną jest: {}.", p.cause)),
            None => (
                Agreement::Unexplained,
                format!("Podane warunki nie powinny tego wywołać. Sprawdź dane wejściowe, a potem inne przyczyny: {}.", s.other_causes()),
            ),
        };
        out.push(Comparison { symptom: s, label: s.label(), agreement, note });
    }
    // Few people have looked at the roots; do not miss what nobody could see
    let looked = observed.iter().any(|s| s.on_roots());
    for p in predicted.iter().filter(|p| p.strength >= OBVIOUS && !observed.contains(&p.symptom) && (looked || !p.symptom.on_roots())) {
        out.push(Comparison {
            symptom: p.symptom,
            label: p.label,
            agreement: Agreement::NotSeen,
            note: format!("Model przewiduje to wyraźnie ({}), a nie zaznaczono tego u Ciebie. Albo objaw dopiero nadejdzie, albo któraś z podanych wartości odbiega od rzeczywistości.", p.cause),
        });
    }
    let confirmed = out.iter().filter(|c| c.agreement == Agreement::Confirmed).count();
    let share = confirmed as f64 / out.len() as f64;
    (out, Some(share))
}

pub fn diagnose(c: &Cultivation) -> Result<Report, String> {
    examine(c, &[c.days]).map(|e| e.report)
}

pub struct Examination {
    pub report: Report,
    pub canopy: Canopy,
    /// Leaves at the end of each requested day
    pub leaves: Vec<Vec<Leaf>>,
    /// Root zone at the end of each requested day
    pub roots: Vec<RootView>,
}

/// Average strength on the worst leaves; damage to a few of them is noticed
const WORST_LEAVES: usize = 4;

/// Damage to leaves as the leaf model gives it
fn seen_on_leaves(day: &Day, leaves: &[Leaf]) -> (Vec<(Symptom, f64)>, Option<String>) {
    let damage: Vec<Vec<(Symptom, f64)>> = leaves.iter().map(|l| leaf_damage(day, l).iter().map(|d| (d.symptom, d.strength)).collect()).collect();
    let seen = Symptom::ALL
        .iter()
        .filter_map(|&s| {
            let mut v: Vec<f64> = damage.iter().map(|d| d.iter().find(|d| d.0 == s).map_or(0.0, |d| d.1)).collect();
            v.sort_by(|a, b| b.total_cmp(a));
            let n = WORST_LEAVES.min(v.len());
            let strength = v[..n].iter().sum::<f64>() / n as f64;
            (strength >= VISIBLE).then_some((s, strength))
        })
        .collect();
    let mut sets: std::collections::BTreeMap<Vec<Symptom>, usize> = Default::default();
    for d in damage.iter().filter(|d| d.len() > 1) {
        let mut set: Vec<Symptom> = d.iter().map(|d| d.0).collect();
        set.sort();
        *sets.entry(set).or_default() += 1;
    }
    let several: usize = sets.values().sum();
    let overlap = sets.iter().max_by_key(|(_, &n)| n).map(|(set, _)| {
        let names: Vec<String> = set.iter().map(|s| s.label().to_lowercase()).collect();
        format!("Na {several} z {} liści modelu widać kilka uszkodzeń naraz. Najczęstszy zestaw: {}.", leaves.len(), names.join(" + "))
    });
    (seen, overlap)
}

/// Diagnosis together with the leaves on the days `at` (ascending). What is seen on the
/// plant refers to the last of them.
pub fn examine(c: &Cultivation, at: &[u32]) -> Result<Examination, String> {
    c.validate()?;
    let (r, roots) = simulate_roots(c, at);
    let canopy = Canopy::new(c, &r.days);
    let leaves = canopy.grow(at);
    let day = &r.days[at[at.len() - 1] as usize - 1];
    let (mut seen, overlap) = seen_on_leaves(day, leaves.last().expect("at least one day"));
    seen.extend(root_damage(&day.roots, c.medium.in_ground).iter().map(|d| (d.symptom, d.strength)));
    let mut ctx = Context { c, r: &r, issues: vec![] };
    ctx.light();
    ctx.temperature();
    ctx.watering();
    ctx.root_zone();
    ctx.ph_and_salinity();
    ctx.nutrients();
    ctx.blossom_end_rot();
    ctx.mixing();
    let mut issues = ctx.issues;
    issues.sort_by(|a, b| b.severity.total_cmp(&a.severity));

    let mut predicted: Vec<PredictedSymptom> = Symptom::ALL
        .iter()
        .filter_map(|&s| {
            // `issues` is sorted, so the first match is the strongest cause
            let issue = issues.iter().find(|i| i.symptoms.contains(&s));
            if s.case().is_some() || s.on_roots() || matches!(s, Symptom::Wilting | Symptom::WiltingWetSoil) {
                let &(_, strength) = seen.iter().find(|l| l.0 == s)?;
                let cause = issue.map_or(s.direct_cause().to_string(), |i| i.title.to_lowercase());
                return Some(PredictedSymptom { symptom: s, label: s.label(), strength, cause });
            }
            let i = issue?;
            // An issue that is itself a symptom (blossom-end rot) lists its causes
            let listed = i.evidence.iter().find_map(|e| e.strip_prefix("Przyczyny: "));
            let cause = listed.map_or(i.title.to_lowercase(), |c| c.trim_end_matches('.').to_string());
            Some(PredictedSymptom { symptom: s, label: s.label(), strength: i.severity, cause })
        })
        .collect();
    predicted.sort_by(|a, b| b.strength.total_cmp(&a.strength));
    let (comparison, agreement) = compare(&c.observed, &predicted);

    let improvements = improvements(c, &r);
    let (plan, after_plan) = plan(c, &r);
    // Blossom-end rot is a consequence: name what causes it, if that is known
    let main = issues.iter().find(|i| i.code != "blossom_end_rot" && i.severity >= 0.25).or(issues.first());
    let rot = issues.iter().any(|i| i.code == "blossom_end_rot");
    let verdict = match main {
        Some(i) if i.severity >= 0.25 && i.code != "blossom_end_rot" && rot => {
            format!("Główny problem: {}. Skutkiem jest też sucha zgnilizna wierzchołkowa owoców.", i.title.to_lowercase())
        }
        Some(i) if i.severity >= 0.5 => format!("Główny problem: {}.", i.title.to_lowercase()),
        Some(i) if i.severity >= 0.15 => format!("Roślina sobie radzi, ale ogranicza ją: {}.", i.title.to_lowercase()),
        _ => "Warunki są dobre. Model nie widzi istotnych ograniczeń.".to_string(),
    };

    let report = Report {
        verdict,
        issues,
        predicted,
        overlap,
        comparison,
        agreement,
        improvements,
        plan,
        now: outcome(&r),
        after_plan,
        assumptions: assumptions(c),
        solutions: c.fertilizers.iter().filter(|f| f.per_litre).map(|f| SolutionInfo { name: f.name.clone(), ppm: f.solution_ppm() }).collect(),
        water_alkalinity_meq: c.water.alkalinity(),
        water_hardness_dh: c.water.hardness_dh(),
        result: r,
    };
    Ok(Examination { report, canopy, leaves, roots })
}

/// Plain-text report for the terminal
pub fn render_text(r: &Report) -> String {
    use std::fmt::Write;
    let mut o = String::new();
    let last = r.result.last();
    let _ = writeln!(o, "{}\n", r.verdict);
    let _ = writeln!(
        o,
        "Po {} dniach: DLI {} mol/m², pH podłoża {}, EC {} mS/cm, zdrowy plon {} g, liście {} m²",
        r.result.days.len(), num(r.result.dli, 0), num(last.ph, 1), num(last.ec, 1), num(r.now.healthy_yield_g, 0), num(last.leaf_area_m2, 2)
    );
    let _ = writeln!(o, "Woda: {} °dH, zasadowość {} meq/l", num(r.water_hardness_dh, 0), num(r.water_alkalinity_meq, 1));
    for i in &r.issues {
        let mark = match i.level {
            Level::Critical => "[!!]",
            Level::Warning => "[! ]",
            Level::Info => "[i ]",
        };
        let _ = writeln!(o, "\n{mark} {}{}", i.title, i.from_day.map_or(String::new(), |d| format!(" (od dnia {d})")));
        for e in &i.evidence {
            let _ = writeln!(o, "     {e}");
        }
        let _ = writeln!(o, "     Co zrobić: {}", i.action);
    }
    if !r.predicted.is_empty() {
        let _ = writeln!(o, "\nCo powinno być widać na roślinie:");
        for p in &r.predicted {
            let _ = writeln!(o, "  - {} ({}): {}", p.label, percent(p.strength.min(1.0)), p.cause);
        }
        if let Some(overlap) = &r.overlap {
            let _ = writeln!(o, "  {overlap}");
        }
    }
    if !r.comparison.is_empty() {
        let _ = writeln!(o, "\nPorównanie z Twoją rośliną (zgodność {}):", percent(r.agreement.unwrap_or(0.0)));
        for c in &r.comparison {
            let mark = match c.agreement {
                Agreement::Confirmed => "zgodne    ",
                Agreement::Unexplained => "niejasne  ",
                Agreement::NotSeen => "nie widać ",
            };
            let _ = writeln!(o, "  {mark} {}\n             {}", c.label, c.note);
        }
    }
    if !r.plan.is_empty() {
        let _ = writeln!(o, "\nPlan, który według modelu daje najwięcej (zdrowy plon {} g → {} g):", num(r.now.healthy_yield_g, 0), num(r.after_plan.healthy_yield_g, 0));
        for (i, p) in r.plan.iter().enumerate() {
            let _ = writeln!(o, "  {}. {p}", i + 1);
        }
    }
    let _ = writeln!(o, "\nZałożenia:");
    for a in &r.assumptions {
        let _ = writeln!(o, "  - {a}");
    }
    o
}
