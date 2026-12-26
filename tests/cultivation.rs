//! Checks of the cultivation model against known chemistry and published ranges, and
//! of the diagnosis built on it.

use capsicum_fspm::crop::*;
use capsicum_fspm::crop_graph;
use capsicum_fspm::diagnosis::{diagnose, Agreement, Report, Symptom};
use capsicum_fspm::graph::TissueType;

fn crop(change: impl FnOnce(&mut Cultivation)) -> Cultivation {
    let mut c = Cultivation::default();
    change(&mut c);
    c
}

fn product(name: &str, dose: f64, every: u32) -> Fertilizer {
    let f = catalog().into_iter().find(|f| f.name.contains(name)).expect(name);
    Fertilizer { dose, every, ..f }
}

fn report(change: impl FnOnce(&mut Cultivation)) -> Report {
    diagnose(&crop(change)).unwrap()
}

fn has(r: &Report, code: &str) -> bool {
    r.issues.iter().any(|i| i.code == code)
}

fn end(c: &Cultivation) -> Day {
    simulate(c).last().clone()
}

#[test]
fn light_units_agree() {
    let sun = |month, hours| Light::Sun { hours, month, latitude: 52.0, place: Place::Outdoor }.dli();
    // Warsaw: ~40-45 mol/m²/day in a sunny June, ~4 in a dull December
    assert!((38.0..50.0).contains(&sun(6, 9.0)), "{}", sun(6, 9.0));
    assert!((2.0..7.0).contains(&sun(12, 1.0)), "{}", sun(12, 1.0));
    assert!((Light::Lamp { ppfd: 500.0, hours: 16.0 }.dli() - 28.8).abs() < 1e-9);
}

#[test]
fn label_is_converted_from_oxides() {
    // 1 g/l of calcium nitrate 15.5 N + 26 CaO = 155 ppm N and 186 ppm Ca
    let ppm = product("Saletra wapniowa", 1.0, 1).solution_ppm();
    assert!((ppm[0] - 155.0).abs() < 0.5 && (ppm[3] - 185.8).abs() < 0.5, "{ppm:?}");
    // Monopotassium phosphate: 22.7% P, 28.2% K
    let ppm = product("monopotasowy", 1.0, 1).solution_ppm();
    assert!((ppm[1] - 227.0).abs() < 1.0 && (ppm[2] - 282.0).abs() < 1.0, "{ppm:?}");
}

#[test]
fn alkalinity_not_ph_of_water_drives_the_medium() {
    let ph = |water_ph, hco3, volume_l| {
        end(&crop(|c| {
            c.water = Water { ph: water_ph, hco3: Some(hco3), ..c.water };
            c.medium.volume_l = volume_l;
        }))
        .ph
    };
    let pure_but_alkaline_ph = ph(8.0, 15.0, 5.0);
    let hard = ph(7.5, 400.0, 5.0);
    assert!(hard > pure_but_alkaline_ph + 1.0, "{hard} {pure_but_alkaline_ph}");
    assert!(ph(5.8, 400.0, 5.0) < hard - 1.0, "acidifying the water removes its alkalinity");
    assert!(ph(7.5, 400.0, 30.0) < hard, "a large pot is buffered better");
}

#[test]
fn ammonium_acidifies_and_nitrate_does_not() {
    let ph = |name: &str| end(&crop(|c| c.fertilizers = vec![product(name, 0.7, 1)])).ph;
    assert!(ph("Siarczan amonu") < 5.0);
    assert!(ph("Saletra wapniowa") > 6.0);
}

#[test]
fn nutrient_uptake_matches_published_proportions() {
    // Field-grown pepper removes N ≈ K > Ca > Mg > P, with 5-10 g N per plant
    let u = simulate(&crop(|c| c.days = 120)).uptake_g;
    let [n, p, k, ca, mg, _] = u;
    assert!((5.0..10.0).contains(&n), "{n}");
    assert!((0.7..1.3).contains(&(k / n)));
    assert!(k > ca && ca > mg && mg > p * 0.8, "{u:?}");
}

#[test]
fn good_conditions_give_no_alarm() {
    let r = report(|_| {});
    assert!(r.issues.iter().all(|i| i.severity < 0.25), "{:?}", r.issues);
    assert!(r.now.healthy_yield_g > 200.0);
    assert!(r.predicted.is_empty(), "{:?}", r.predicted);
}

#[test]
fn hard_water_causes_iron_chlorosis_and_the_plan_cures_it() {
    let r = report(|c| {
        c.medium.volume_l = 5.0;
        c.water = Water { ph: 7.8, ca: 130.0, mg: 25.0, na: 15.0, hco3: Some(420.0) };
        c.observed = vec![Symptom::YoungLeavesInterveinal, Symptom::FlowerDrop];
    });
    assert!(has(&r, "high_ph"), "{:?}", r.issues);
    let of = |s| r.comparison.iter().find(|c| c.symptom == s).unwrap().agreement;
    assert_eq!(of(Symptom::YoungLeavesInterveinal), Agreement::Confirmed);
    assert_eq!(of(Symptom::FlowerDrop), Agreement::Unexplained);
    assert!((r.agreement.unwrap() - 0.5).abs() < 1e-9);
    assert!(r.after_plan.healthy_yield_g > 1.3 * r.now.healthy_yield_g);
}

#[test]
fn symptoms_that_were_not_reported_are_listed() {
    let hard = |observed| {
        report(|c| {
            c.medium.volume_l = 5.0;
            c.water = Water { ph: 7.8, ca: 130.0, mg: 25.0, na: 15.0, hco3: Some(420.0) };
            c.observed = observed;
        })
    };
    let r = hard(vec![Symptom::BlossomEndRot]);
    assert!(r.comparison.iter().any(|c| c.symptom == Symptom::YoungLeavesInterveinal && c.agreement == Agreement::NotSeen));
    assert!(hard(vec![]).comparison.is_empty(), "no claim about a plant nobody described");
}

#[test]
fn blossom_end_rot_has_several_causes() {
    let ber = |change: fn(&mut Cultivation)| simulate(&crop(change)).ber_share;
    assert!(ber(|_| {}) < 0.05);
    let drought = ber(|c| c.irrigation = Irrigation { when_dry: false, litres: 1.0, every_days: 5 });
    assert!(drought > 0.2, "{drought}");
    let no_calcium = ber(|c| {
        c.medium.kind = MediumKind::Coco;
        c.water = Water { ph: 6.5, ca: 5.0, mg: 2.0, na: 5.0, hco3: Some(10.0) };
        c.fertilizers = vec![product("20-20-20", 1.0, 1)];
    });
    assert!(no_calcium > 0.2, "{no_calcium}");
}

#[test]
fn overfeeding_is_named_as_the_main_problem() {
    let r = report(|c| c.fertilizers = vec![product("20-20-20", 5.0, 1)]);
    assert!(r.result.last().ec > 5.0);
    assert!(r.verdict.contains("Główny problem") && !r.verdict.starts_with("Główny problem: sucha"), "{}", r.verdict);
    assert!(r.after_plan.healthy_yield_g > r.now.healthy_yield_g);
}

#[test]
fn other_limits_are_recognised() {
    let dark = report(|c| c.light = Light::Sun { hours: 2.0, month: 2, latitude: 52.0, place: Place::Windowsill });
    assert!(has(&dark, "low_light"));
    let hot = report(|c| c.climate = Climate { t_day: 38.0, t_night: 26.0, ..c.climate });
    assert!(hot.now.healthy_yield_g < 0.3 * report(|_| {}).now.healthy_yield_g);
    assert!(hot.predicted.iter().any(|p| p.symptom == Symptom::FlowerDrop));
    let drowned = report(|c| {
        c.medium.drains = false;
        c.irrigation = Irrigation { when_dry: false, litres: 2.0, every_days: 1 };
    });
    assert!(drowned.predicted.iter().any(|p| p.symptom == Symptom::WiltingWetSoil));
}

#[test]
fn soilless_medium_lives_on_the_feed() {
    let grow = |fertilizers| {
        end(&crop(|c| {
            c.medium.kind = MediumKind::Perlite;
            c.water = Water { ph: 5.8, ..c.water };
            c.fertilizers = fertilizers;
        }))
        .vegetative_g
    };
    let (fed, starved) = (grow(vec![product("15-5-15", 1.0, 1)]), grow(vec![]));
    assert!(fed > 30.0 && starved < 0.3 * fed, "{fed} {starved}");
}

#[test]
fn every_catalogue_product_and_medium_runs() {
    use MediumKind::*;
    for f in catalog() {
        let c = crop(|c| c.fertilizers = vec![f.clone()]);
        c.validate().unwrap_or_else(|e| panic!("{}: {e}", f.name));
    }
    for kind in [Peat, Coco, Loam, Sand, Clay, Perlite] {
        for start in [StartStage::Seedling, StartStage::Transplant, StartStage::Flowering] {
            let r = simulate(&crop(|c| {
                c.medium.kind = kind;
                c.plant.start = start;
            }));
            for d in &r.days {
                let numbers = [d.water, d.ec, d.ph, d.vegetative_g, d.fruit_dry_g, d.ber_risk, d.transpiration_l];
                assert!(numbers.iter().chain(&d.solution).chain(&d.tissue).all(|x| x.is_finite() && *x >= 0.0), "{kind:?} {d:?}");
            }
        }
    }
}

#[test]
fn input_is_checked() {
    assert!(crop(|c| c.climate.t_day = 200.0).validate().is_err());
    assert!(crop(|c| c.medium.volume_l = 0.0).validate().is_err());
    assert!(crop(|c| c.water.ph = f64::NAN).validate().is_err());
    assert!(crop(|c| c.irrigation = Irrigation { when_dry: false, litres: 1.0, every_days: 0 }).validate().is_err());
    let c = Cultivation::default();
    assert_eq!(serde_json::from_str::<Cultivation>(&serde_json::to_string(&c).unwrap()).unwrap(), c);
    assert!(serde_json::from_str::<Cultivation>(r#"{"watre": {}}"#).is_err(), "typos must not pass silently");
}

#[test]
fn overlapping_deficiencies_are_all_shown() {
    // Far too much feed without calcium, on coco: salt scorch and Ca deficiency
    let c = crop(|c| {
        c.medium.kind = MediumKind::Coco;
        c.water = Water { ph: 6.5, ca: 5.0, mg: 2.0, na: 5.0, hco3: Some(10.0) };
        c.fertilizers = vec![product("20-20-20", 4.0, 1)];
    });
    let r = simulate(&c);
    let (_, organs) = crop_graph::at_harvest(&c, &r);
    let most = organs.iter().max_by_key(|o| o.damage.len()).unwrap();
    assert!(most.damage.len() >= 2, "{most:?}");
    assert!(most.damage.windows(2).all(|d| d[0].strength >= d[1].strength));
    assert_eq!(most.symptom, Some(most.damage[0].symptom));
    assert!(organs.iter().flat_map(|o| &o.damage).all(|d| (0.0..=1.0).contains(&d.strength)));
}

#[test]
fn deficiency_shows_in_the_right_leaves() {
    let leaves = |c: &Cultivation| {
        let r = simulate(c);
        let (g, organs) = crop_graph::at_harvest(c, &r);
        assert_eq!(g.graph.node_count(), organs.len());
        assert!(g.graph.node_weights().all(|n| n.auxin.is_finite()));
        g.graph.node_weights().zip(organs).filter(|(n, _)| n.tissue_type == TissueType::LeafPrimordium).map(|(_, o)| o).collect::<Vec<_>>()
    };
    let iron = leaves(&crop(|c| {
        c.medium.volume_l = 5.0;
        c.water = Water { ph: 7.8, ca: 130.0, mg: 25.0, na: 15.0, hco3: Some(420.0) };
    }));
    assert_eq!(iron[0].symptom, None);
    assert_eq!(iron.last().unwrap().symptom, Some(Symptom::YoungLeavesInterveinal));
    let nitrogen = leaves(&crop(|c| {
        c.medium.volume_l = 3.0;
        c.fertilizers = vec![];
    }));
    assert!(nitrogen[0].symptom.is_some() && nitrogen[0].health < nitrogen.last().unwrap().health);
}

#[test]
fn several_mistakes_give_crossed_symptoms() {
    // Hard water, feed without potassium and too little water
    let hard = Water { ph: 7.8, ca: 130.0, mg: 25.0, na: 15.0, hco3: Some(420.0) };
    let dry = Irrigation { when_dry: false, litres: 1.0, every_days: 2 };
    let base = |c: &mut Cultivation| {
        c.medium.volume_l = 5.0;
        c.water = hard;
        c.irrigation = dry;
        c.fertilizers = vec![product("Saletra wapniowa", 0.5, 1)];
    };
    let sees = |r: &Report, s| r.predicted.iter().any(|p| p.symptom == s && p.strength > 0.3);
    let all = report(base);
    assert!(sees(&all, Symptom::OldLeafEdgesBurnt) && sees(&all, Symptom::YoungLeavesInterveinal) && sees(&all, Symptom::DroughtScorch), "{:?}", all.predicted);
    assert!(all.overlap.is_some());
    let (_, organs) = {
        let c = crop(base);
        crop_graph::at_harvest(&c, &simulate(&c))
    };
    assert!(organs.iter().any(|o| o.damage.len() >= 3), "one leaf shows all three");
    // The plan deals with the feed, not only with the pot and the water
    assert!(all.plan.iter().any(|p| p.contains("6-12-36") || p.contains("potas")), "{:?}", all.plan);
    // Each symptom goes away with its own cause
    let watered = report(|c| {
        base(c);
        c.irrigation = Irrigation::default();
    });
    assert!(!sees(&watered, Symptom::DroughtScorch) && sees(&watered, Symptom::OldLeafEdgesBurnt), "{:?}", watered.predicted);
    let soft = report(|c| {
        base(c);
        c.water = Water { ph: 6.0, hco3: Some(30.0), ..hard };
    });
    assert!(!sees(&soft, Symptom::YoungLeavesInterveinal) && sees(&soft, Symptom::OldLeafEdgesBurnt), "{:?}", soft.predicted);
}

#[test]
fn water_balance_closes() {
    for c in [crop(|_| {}), crop(|c| c.medium.volume_l = 2.0), crop(|c| c.irrigation = Irrigation { when_dry: false, litres: 0.4, every_days: 1 })] {
        let r = simulate(&c);
        let soil = capsicum_fspm::roots::Soil::new(&c.medium);
        let span = soil.capacity() - soil.at_wilting();
        let rain = c.climate.rain_mm_week;
        assert_eq!(rain, 0.0);
        let change = (r.last().water - 1.0) * span;
        assert!((r.watered_l - r.drained_l - r.transpired_l - change).abs() < 1e-6, "{} {change}", r.watered_l - r.drained_l - r.transpired_l);
    }
}

#[test]
fn root_damage_reaches_the_shoot() {
    let sees = |r: &Report, s| r.predicted.iter().any(|p| p.symptom == s && p.strength > 0.25);
    // Garden soil in a pot: rot below, wilting above, and too little Ca for the fruits
    let clay = report(|c| c.medium.kind = MediumKind::Clay);
    assert!(has(&clay, "airless_roots") && sees(&clay, Symptom::RootsRotten) && sees(&clay, Symptom::RootsShallow), "{:?}", clay.predicted);
    assert!(sees(&clay, Symptom::BlossomEndRot) && clay.plan.iter().any(|p| p.contains("Podłoże doniczkowe")), "{:?}", clay.plan);
    // The bigger the pot, the better, but with less and less gain
    let grams = |v| report(|c| c.medium.volume_l = v).now.healthy_yield_g;
    let g = [2.0, 4.0, 8.0, 16.0].map(grams);
    assert!(g.windows(2).all(|w| w[1] > w[0]) && g[3] / g[2] < g[1] / g[0], "{g:?}");
    let small = report(|c| c.medium.volume_l = 3.0);
    assert!(has(&small, "root_bound") && sees(&small, Symptom::RootBound));
    // A flooded plant wilts for lack of oxygen, not of water
    let drowned = report(|c| {
        c.medium.drains = false;
        c.irrigation = Irrigation { when_dry: false, litres: 2.0, every_days: 1 };
    });
    assert!(drowned.verdict.contains("zalane") && !has(&drowned, "drought"), "{}", drowned.verdict);
}

#[test]
fn roots_nobody_looked_at_are_not_held_against_the_grower() {
    let clay = |observed| {
        report(|c| {
            c.medium.kind = MediumKind::Clay;
            c.observed = observed;
        })
    };
    let missed = |r: &Report, s| r.comparison.iter().any(|c| c.symptom == s && c.agreement == Agreement::NotSeen);
    assert!(!missed(&clay(vec![Symptom::BlossomEndRot]), Symptom::RootsRotten));
    assert!(missed(&clay(vec![Symptom::RootsShallow]), Symptom::RootsRotten));
}
