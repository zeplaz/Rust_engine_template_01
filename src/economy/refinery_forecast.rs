//! PK-7 planning only. The live economy must not post this illustrative batch.
use super::petroleum_inventory::{Cargo, CrudeGrade, InventoryError, PetroleumInventory, Product};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

/// Sulfur mass fraction (mg/kg) at or above which a grade is sour.
pub const SOUR_THRESHOLD_MG_PER_KG: u32 = 5000;

#[derive(Clone, Debug, Deserialize)]
pub struct Feed {
    pub grade: CrudeGrade,
    pub cuts: Vec<u16>,
    /// Treatment gate. Must agree with `sulfur_mg_per_kg >= SOUR_THRESHOLD_MG_PER_KG`.
    pub sour: bool,
    pub api_gravity: f32,
    pub sulfur_mg_per_kg: u32,
    /// Density at 15 C in kg/m3.
    pub density_kg_m3: u32,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Upgrade {
    pub stage: String,
    pub cuts: Vec<u16>,
}

/// Volume in m3 of `kg` at the given density.
pub fn volume_m3(kg: u64, density_kg_m3: u32) -> f64 {
    kg as f64 / f64::from(density_kg_m3)
}

/// Sulfur mass in kg (floor) for `kg` of crude.
pub fn sulfur_kg(kg: u64, sulfur_mg_per_kg: u32) -> u64 {
    (u128::from(kg) * u128::from(sulfur_mg_per_kg) / 1_000_000) as u64
}

/// Pure integer cut cascade: feed grade first, then live stages in declared order.
/// Returns Gasoline, Diesel, JetFuel and Residue masses. Does not apply the sour gate.
pub fn cascade(feed: &Feed, upgrades: &[Upgrade], live: &BTreeSet<String>, kg: u64)
    -> Result<BTreeMap<Product, u64>, String>
{
    let mut remaining = kg;
    let mut products_kg = BTreeMap::new();
    let stages = upgrades.iter().filter(|u| live.contains(&u.stage)).map(|u| &u.cuts);
    for fractions in std::iter::once(&feed.cuts).chain(stages) {
        let pool = u128::from(remaining);
        for (product, share) in [Product::Gasoline, Product::Diesel, Product::JetFuel]
            .into_iter().zip(fractions)
        {
            let mass = (pool * u128::from(*share) / 1000) as u64;
            remaining = remaining.checked_sub(mass).ok_or("invalid product balance")?;
            *products_kg.entry(product).or_insert(0_u64) += mass;
        }
    }
    products_kg.insert(Product::Residue, remaining);
    Ok(products_kg)
}

#[derive(Deserialize)]
pub struct Scenarios {
    version: u32,
    pub grades: Vec<Feed>,
    pub upgrades: Vec<Upgrade>,
}

#[derive(Debug)]
pub struct Batch {
    pub grade: CrudeGrade,
    pub processed_kg: u64,
    pub products_kg: BTreeMap<Product, u64>,
    pub missing: Vec<String>,
}

impl Scenarios {
    pub fn load() -> Result<Self, String> {
        let raw = include_str!("../../assets/configs/refinery_scenarios.ron");
        let data: Self = ron::from_str(raw).map_err(|e| e.to_string())?;
        if data.version != 2 {
            return Err("Unsupported refinery scenario version; expected 2".into());
        }
        let grades: BTreeSet<_> = data.grades.iter().map(|f| f.grade).collect();
        if data.version != 2 || grades.len() != 4 || data.grades.len() != grades.len() {
            return Err("invalid refinery grades or version".into());
        }
        for f in &data.grades {
            if f.sour != (f.sulfur_mg_per_kg >= SOUR_THRESHOLD_MG_PER_KG) {
                return Err(format!("{:?}: sour flag disagrees with sulfur", f.grade));
            }
            let derived = (999.0_f64 * 141.5 / (f64::from(f.api_gravity) + 131.5)).round();
            if (f64::from(f.density_kg_m3) - derived).abs() > 2.0 {
                return Err(format!("{:?}: density disagrees with API gravity", f.grade));
            }
        }
        for cuts in data.grades.iter().map(|f| &f.cuts).chain(data.upgrades.iter().map(|u| &u.cuts)) {
            if cuts.len() != 3 || cuts.iter().map(|v| u32::from(*v)).sum::<u32>() > 1000 {
                return Err("invalid product fractions".into());
            }
        }
        Ok(data)
    }

    /// Stage names come from the selected kit recipe. Parallel units satisfy one stage.
    pub fn forecast(&self, grade: CrudeGrade, kg: u64, required: &[String], live: &BTreeSet<String>)
        -> Result<Batch, String>
    {
        let feed = self.grades.iter().find(|g| g.grade == grade).ok_or("unknown feed")?;
        let mut missing: Vec<_> = required.iter().filter(|s| !live.contains(*s)).cloned().collect();
        if feed.sour {
            for name in ["hydrotreating", "sulfur_recovery"] {
                if !live.contains(name) && !missing.iter().any(|s| s == name) {
                    missing.push(name.to_owned());
                }
            }
        }
        let processed_kg = if missing.is_empty() { kg } else { 0 };
        let products_kg = cascade(feed, &self.upgrades, live, processed_kg)?;
        Ok(Batch { grade, processed_kg, products_kg, missing })
    }
}

impl Batch {
    /// Always returns a detached planning inventory. A failed conversion leaves its input untouched.
    pub fn preview_inventory(&self, stock: &PetroleumInventory) -> Result<PetroleumInventory, InventoryError> {
        let mut after = stock.clone();
        if self.processed_kg > 0 {
            after.withdraw(Cargo::Crude(self.grade), self.processed_kg)?;
            for (&product, &kg) in &self.products_kg {
                if kg > 0 {
                    after.deposit(Cargo::Product(product), kg)?;
                }
            }
        }
        Ok(after)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CASES: &str = include_str!("../../tools/mcp/python/tests/fixtures/refinery_forecast_cases.json");

    #[derive(Deserialize)]
    struct Expect {
        #[serde(rename = "Gasoline")] gasoline: u64,
        #[serde(rename = "Diesel")] diesel: u64,
        #[serde(rename = "JetFuel")] jet: u64,
        #[serde(rename = "Residue")] residue: u64,
        processed: u64,
    }

    #[derive(Deserialize)]
    struct Case {
        grade: CrudeGrade,
        kg: u64,
        stages: Vec<String>,
        expect: Expect,
    }

    #[test]
    fn cascade_matches_shared_fixture() {
        let scenarios = Scenarios::load().expect("scenarios load");
        let cases: Vec<Case> = serde_json::from_str(CASES).expect("fixture parses");
        assert!(!cases.is_empty());
        for c in cases {
            let live: BTreeSet<String> = c.stages.iter().cloned().collect();
            let b = scenarios.forecast(c.grade, c.kg, &[], &live).expect("forecast");
            let get = |p| b.products_kg.get(&p).copied().unwrap_or(0);
            let e = &c.expect;
            assert_eq!(b.processed_kg, e.processed, "{:?} processed", c.grade);
            assert_eq!(
                [get(Product::Gasoline), get(Product::Diesel), get(Product::JetFuel), get(Product::Residue)],
                [e.gasoline, e.diesel, e.jet, e.residue],
                "{:?} {:?}", c.grade, c.stages
            );
        }
    }

    #[test]
    fn helpers_are_exact() {
        assert_eq!(sulfur_kg(1_000_000, 3000), 3000);
        assert_eq!(sulfur_kg(999, 3000), 2);
        assert!((volume_m3(834, 834) - 1.0).abs() < 1e-12);
    }
}
