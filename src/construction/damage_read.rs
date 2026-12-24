//! VD-D1 — operator-facing damage read from dam / site integrity (presentation helpers).
//!
//! Pure: cards and the event log call these; they never write sim state.

use super::dam_barrier::DamBody;
use super::demolish::{
    DestructibleDamage, DestructibleDamageStage, SiteColumnIntegrity, DESTRUCTIBLE_COLLAPSE_INTEGRITY,
};

/// Operator status ladder for dams and sites after strikes / collapse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StructureDamageRead {
    Operational,
    Damaged,
    Breached,
    Failed,
}

impl StructureDamageRead {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Operational => "Operational",
            Self::Damaged => "Damaged",
            Self::Breached => "Breached",
            Self::Failed => "Failed",
        }
    }
}

/// Columns counting as broken for the card (`integrity < 0.5`).
#[must_use]
pub fn broken_column_count(columns: &[f32]) -> usize {
    columns.iter().filter(|i| **i < 0.5).count()
}

/// Dam status from body integrity + live breach flow.
#[must_use]
pub fn dam_structure_damage_read(body: &DamBody, breach_flow_m3s: f32) -> StructureDamageRead {
    let broken = broken_column_count(&body.column_integrity);
    let n = body.column_integrity.len().max(1);
    if body.damage_stage.is_terminal() || body.integrity_01 <= DESTRUCTIBLE_COLLAPSE_INTEGRITY {
        return StructureDamageRead::Failed;
    }
    // Breached: water pouring through, ≥ half the columns gone, or Compromised stage.
    if breach_flow_m3s > 5.0 || broken * 2 >= n || body.damage_stage == DestructibleDamageStage::Compromised
    {
        return StructureDamageRead::Breached;
    }
    if body.integrity_01 < 0.98
        || broken > 0
        || body.damage_stage != DestructibleDamageStage::Intact
    {
        return StructureDamageRead::Damaged;
    }
    StructureDamageRead::Operational
}

/// One-line dam card / ops strip: `Breached — 38% integrity · 4 broken cols · breach 120 m³/s`.
#[must_use]
pub fn dam_damage_card_line(body: &DamBody, breach_flow_m3s: f32) -> String {
    let read = dam_structure_damage_read(body, breach_flow_m3s);
    let pct = (body.integrity_01.clamp(0.0, 1.0) * 100.0).round() as i32;
    let broken = broken_column_count(&body.column_integrity);
    let mut line = format!("{} — {}% integrity", read.label(), pct);
    if broken > 0 {
        line.push_str(&format!(" · {broken} broken cols"));
    }
    if breach_flow_m3s > 0.5 {
        if breach_flow_m3s >= 100.0 {
            line.push_str(&format!(" · breach {breach_flow_m3s:.0} m³/s"));
        } else {
            line.push_str(&format!(" · breach {breach_flow_m3s:.1} m³/s"));
        }
    }
    line
}

/// Generic site damage read from [`DestructibleDamage`] + optional column integrity.
#[must_use]
pub fn site_structure_damage_read(
    dmg: Option<&DestructibleDamage>,
    columns: Option<&SiteColumnIntegrity>,
) -> StructureDamageRead {
    let stage = dmg.map(|d| d.stage).unwrap_or_default();
    let mean = columns.map(|c| c.mean()).unwrap_or(1.0);
    let broken = columns.map(|c| broken_column_count(&c.columns)).unwrap_or(0);
    if stage.is_terminal() || mean <= DESTRUCTIBLE_COLLAPSE_INTEGRITY {
        return StructureDamageRead::Failed;
    }
    if stage == DestructibleDamageStage::Compromised || broken > 0 && mean < 0.7 {
        return StructureDamageRead::Breached;
    }
    if stage != DestructibleDamageStage::Intact || mean < 0.98 || broken > 0 {
        return StructureDamageRead::Damaged;
    }
    StructureDamageRead::Operational
}

#[must_use]
pub fn site_damage_card_line(
    dmg: Option<&DestructibleDamage>,
    columns: Option<&SiteColumnIntegrity>,
) -> Option<String> {
    let read = site_structure_damage_read(dmg, columns);
    if read == StructureDamageRead::Operational {
        return None;
    }
    let mean = columns.map(|c| c.mean()).unwrap_or_else(|| match dmg.map(|d| d.stage) {
        Some(DestructibleDamageStage::Scarred) => 0.85,
        Some(DestructibleDamageStage::Compromised) => 0.55,
        Some(DestructibleDamageStage::Collapsed) => 0.0,
        _ => 1.0,
    });
    let pct = (mean.clamp(0.0, 1.0) * 100.0).round() as i32;
    let broken = columns.map(|c| broken_column_count(&c.columns)).unwrap_or(0);
    let mut line = format!("Structure: {} — {}% integrity", read.label(), pct);
    if broken > 0 {
        line.push_str(&format!(" · {broken} broken cols"));
    }
    Some(line)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::construction::DamKind;

    fn body(integrity: f32, cols: Vec<f32>, stage: DestructibleDamageStage) -> DamBody {
        DamBody {
            kind: DamKind::Gravity,
            crest_m: 40.0,
            half_span: 4,
            powerhouse: false,
            powerhouse_integrity_01: 1.0,
            barrier_installed: true,
            integrity_01: integrity,
            damage_stage: stage,
            column_integrity: cols,
            downstream: bevy::math::IVec2::NEG_Y,
        }
    }

    #[test]
    fn intact_dam_reads_operational() {
        let b = body(1.0, vec![1.0; 8], DestructibleDamageStage::Intact);
        assert_eq!(dam_structure_damage_read(&b, 0.0), StructureDamageRead::Operational);
        assert!(dam_damage_card_line(&b, 0.0).starts_with("Operational"));
    }

    #[test]
    fn strike_damage_reads_damaged_then_breached() {
        let damaged = body(0.8, vec![1.0, 1.0, 0.4, 1.0], DestructibleDamageStage::Scarred);
        assert_eq!(dam_structure_damage_read(&damaged, 0.0), StructureDamageRead::Damaged);
        let breached = body(0.55, vec![0.2, 0.2, 1.0, 1.0], DestructibleDamageStage::Compromised);
        assert_eq!(dam_structure_damage_read(&breached, 0.0), StructureDamageRead::Breached);
        let flowing = body(0.7, vec![1.0; 6], DestructibleDamageStage::Scarred);
        assert_eq!(dam_structure_damage_read(&flowing, 40.0), StructureDamageRead::Breached);
        let line = dam_damage_card_line(&breached, 120.0);
        assert!(line.contains("Breached"));
        assert!(line.contains("integrity"));
        assert!(line.contains("breach"));
    }

    #[test]
    fn collapsed_dam_reads_failed() {
        let b = body(0.05, vec![0.0; 4], DestructibleDamageStage::Collapsed);
        assert_eq!(dam_structure_damage_read(&b, 0.0), StructureDamageRead::Failed);
    }

    #[test]
    fn site_card_omits_operational_line() {
        assert!(site_damage_card_line(None, None).is_none());
        let dmg = DestructibleDamage {
            stage: DestructibleDamageStage::Scarred,
            held_micros: 0,
        };
        let cols = SiteColumnIntegrity {
            columns: vec![0.9, 0.4, 1.0],
        };
        let line = site_damage_card_line(Some(&dmg), Some(&cols)).expect("damaged");
        assert!(line.contains("Damaged") || line.contains("Breached"));
    }
}
