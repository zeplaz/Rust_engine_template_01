//! L1 failure explanation — map raw validation tokens to operational language.
//!
//! See `prompts/guides/operational_feedback_language_v1.md`.

use crate::strategic::{SiteArchetype, SitePlacementValidation};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValidationSeverity {
    Info,
    Warning,
    Error,
}

#[derive(Clone, Debug)]
pub struct ValidationDiagnostic {
    pub severity: ValidationSeverity,
    pub message: String,
}

/// Human-readable diagnostics for ghost placement / commit gating.
pub fn diagnostics_from_site_validation(v: &SitePlacementValidation) -> Vec<ValidationDiagnostic> {
    let mut out = Vec::new();
    for e in &v.errors {
        out.push(ValidationDiagnostic {
            severity: ValidationSeverity::Error,
            message: map_error_token(e),
        });
    }
    for w in &v.warnings {
        out.push(ValidationDiagnostic {
            severity: ValidationSeverity::Warning,
            message: map_warning_token(w),
        });
    }
    if out.is_empty() && v.allows_commit {
        out.push(ValidationDiagnostic {
            severity: ValidationSeverity::Info,
            message: "Placement checks pass — commit when ready.".into(),
        });
    }
    out
}

/// First blocking reason, or strongest warning, for one-line HUD context.
pub fn primary_validation_message(v: &SitePlacementValidation) -> Option<String> {
    let diags = diagnostics_from_site_validation(v);
    diags
        .iter()
        .find(|d| d.severity == ValidationSeverity::Error)
        .map(|d| d.message.clone())
        .or_else(|| {
            diags
                .iter()
                .find(|d| d.severity == ValidationSeverity::Warning)
                .map(|d| d.message.clone())
        })
        .or_else(|| {
            if v.errors.is_empty() && v.warnings.is_empty() && !v.allows_commit {
                Some("Placement blocked — see terrain & logistics overlays.".into())
            } else {
                None
            }
        })
}

/// What the player reads while placing: what stops it, then the two most important notes.
#[must_use]
pub fn placement_lines(v: &SitePlacementValidation) -> Vec<String> {
    let errors = v.errors.iter().take(1).map(|e| map_error_token(e));
    errors.chain(v.warnings.iter().take(2).map(|w| map_warning_token(w))).collect()
}

#[inline]
pub fn site_archetype_operational_name(a: SiteArchetype) -> &'static str {
    match a {
        SiteArchetype::CivilHousing => "Civil housing district",
        SiteArchetype::Factory => "Industrial plant",
        SiteArchetype::PowerPlant => "Power complex",
        SiteArchetype::RailDepot => "Rail / logistics hub",
        SiteArchetype::MilitaryBase => "Military base",
        SiteArchetype::Airbase => "Airbase",
        SiteArchetype::RadarSite => "Radar site",
        SiteArchetype::SensorPost => "Sensor post",
        SiteArchetype::TrenchLine => "Trench line",
        SiteArchetype::BunkerComplex => "Bunker complex",
        SiteArchetype::DefensiveWall => "Defensive wall",
        SiteArchetype::DragonTeeth => "Dragon's teeth",
        SiteArchetype::Minefield => "Minefield",
        SiteArchetype::FuelDepot => "Fuel depot",
        SiteArchetype::WaterPlant => "Water / utilities plant",
        SiteArchetype::Dam => "Dam / embankment",
    }
}

/// Player label when placing from Defense catalog — matches committed site identity.
#[inline]
pub fn defense_place_display_name(kind: crate::construction::DefenseKind) -> &'static str {
    site_archetype_operational_name(kind.site_archetype())
}

fn map_error_token(raw: &str) -> String {
    match raw {
        "terrain" => "Terrain not viable — check slope, water, or geology for this structure.".into(),
        "network_access" => {
            format!(
                "Needs a road: none within {} tiles. Lay one to this spot with Roads, then place this.",
                crate::strategic::ROAD_ACCESS_TILES
            )
        }
        "insufficient_concrete" => {
            crate::gui::hud::sim_hud_copy::REASON_INSUFFICIENT_CONCRETE.to_string()
        }
        "insufficient_staged_stock" => {
            crate::gui::hud::sim_hud_copy::REASON_INSUFFICIENT_STAGED.to_string()
        }
        "stock_still_in_transit" => {
            crate::gui::hud::sim_hud_copy::REASON_STOCK_IN_TRANSIT.to_string()
        }
        "footprint_on_ruin" => {
            "A ruin stands here — click it and press Clear, then build once the rubble is hauled away.".into()
        }
        x if x.starts_with("out_") => format!("Operational constraint: {}", x.replace('_', " ")),
        _ => format!("Cannot place: {}", raw.replace('_', " ")),
    }
}

fn map_warning_token(raw: &str) -> String {
    match raw {
        "sparse_logistics_reach" => {
            "Logistics reach is weak — site may be hard to supply once built.".into()
        }
        _ => format!("Note: {}", raw.replace('_', " ")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terrain_error_maps_to_operational_copy() {
        let v = SitePlacementValidation {
            valid: false,
            allows_commit: false,
            errors: vec!["terrain".into()],
            ..Default::default()
        };
        let d = diagnostics_from_site_validation(&v);
        assert!(d.iter().any(|x| x.severity == ValidationSeverity::Error));
        assert!(
            d[0].message.contains("Terrain"),
            "{}",
            d[0].message
        );
    }

    #[test]
    fn sparse_logistics_emits_warning_diagnostic() {
        let v = SitePlacementValidation {
            valid: true,
            allows_commit: true,
            warnings: vec!["sparse_logistics_reach".into()],
            ..Default::default()
        };
        let d = diagnostics_from_site_validation(&v);
        assert!(
            d.iter().any(|x| x.message.contains("Logistics reach")),
            "{d:?}"
        );
    }

    #[test]
    fn the_player_reads_what_stops_a_building_before_its_notes() {
        let v = SitePlacementValidation {
            errors: vec!["network_access".into(), "terrain".into()],
            warnings: vec!["floods 4 ha".into(), "sparse_logistics_reach".into(), "third".into()],
            ..Default::default()
        };
        let lines = placement_lines(&v);
        assert_eq!(lines.len(), 3, "{lines:?}");
        assert!(lines[0].contains("Needs a road") && lines[1].contains("floods 4 ha"), "{lines:?}");
    }

    #[test]
    fn ruin_error_tells_the_player_to_clear_it() {
        let v = SitePlacementValidation {
            valid: false,
            allows_commit: false,
            errors: vec![crate::construction::ruin::FOOTPRINT_ON_RUIN_ERROR.into()],
            ..Default::default()
        };
        let msg = primary_validation_message(&v).expect("reason");
        assert!(msg.contains("ruin") && msg.contains("Clear"), "{msg}");
    }

    #[test]
    fn insufficient_concrete_maps_to_locked_copy() {
        let v = SitePlacementValidation {
            valid: false,
            allows_commit: false,
            errors: vec!["insufficient_concrete".into()],
            ..Default::default()
        };
        let msg = primary_validation_message(&v).expect("reason");
        assert_eq!(
            msg,
            crate::gui::hud::sim_hud_copy::REASON_INSUFFICIENT_CONCRETE
        );
    }
}
