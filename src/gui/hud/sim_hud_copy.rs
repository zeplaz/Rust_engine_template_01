//! Locked sim HUD copy — [`src/dev/sim_hud_copy_registry_v1.md`].

use bevy::prelude::KeyCode;

use crate::construction::{ActiveBuildTool, BuildTool, ToolContext};
use crate::gui::InputBindings;

pub const PICKER_TITLE_ZONE: &str = "Zones";
pub const PICKER_TITLE_ROADS: &str = "Roads";
pub const PICKER_TITLE_INDUSTRY: &str = "Industry";
pub const PICKER_TITLE_UTILITIES: &str = "Power";
pub const PICKER_TITLE_SHAPES: &str = "Ecology";
pub const PICKER_TITLE_DEFENSE: &str = "Defense";
pub const PICKER_TITLE_SHOPS_LOGISTICS: &str = "Shops and logistics";
/// Rail button text of the shops slot: its symbol, then the slot word.
pub const RAIL_TEXT_SHOPS_LOGISTICS: &str = "⌂ Shops and logistics";
pub const RAIL_TOOLTIP_SHOPS_LOGISTICS: &str =
    "Shops and logistics: retail, warehouses, terminals and yards";
pub const PICKER_LAND_TOOLS_NOTE: &str =
    "Clear trees, or send a bulldozer or front loader to work the ground. Tree planting comes later.";
pub const PICKER_SECTION_LAND: &str = "Land";
pub const PICKER_SECTION_DOZER: &str = "Bulldozer";
pub const PICKER_SECTION_LOADER: &str = "Front loader";
pub const PICKER_ROW_CLEAR_AREA: &str = "Clear area";
pub const PICKER_ROW_CAPTION_CLEAR_AREA: &str = "drag a box; trucks bring the timber to a depot";
pub const PICKER_ROW_FIREBREAK: &str = "Firebreak";
pub const PICKER_ROW_CAPTION_FIREBREAK: &str = "Cleared fuel strip";

/// Player-facing build-rail word for a tool that already exists.
/// Letter atlas ids (RD/RL/UT/IN/CV) are not labels.
#[must_use]
pub const fn rail_player_label(ctx: ToolContext) -> &'static str {
    match ctx {
        ToolContext::None => "—",
        ToolContext::Roads => PICKER_TITLE_ROADS,
        ToolContext::Rail => "Rail",
        ToolContext::Utilities => PICKER_TITLE_UTILITIES,
        ToolContext::Military => PICKER_TITLE_DEFENSE,
        ToolContext::Industry => PICKER_TITLE_INDUSTRY,
        ToolContext::ShopsLogistics => PICKER_TITLE_SHOPS_LOGISTICS,
        ToolContext::Ecology => PICKER_TITLE_SHAPES,
        ToolContext::Civil => PICKER_TITLE_ZONE,
    }
}

/// Text painted on a rail button: the slot word, with its symbol where the slot has one.
#[must_use]
pub const fn rail_slot_text(ctx: ToolContext) -> &'static str {
    match ctx {
        ToolContext::ShopsLogistics => RAIL_TEXT_SHOPS_LOGISTICS,
        _ => rail_player_label(ctx),
    }
}

/// Hover text of a rail button, for slots whose word needs spelling out.
#[must_use]
pub const fn rail_slot_tooltip(ctx: ToolContext) -> Option<&'static str> {
    match ctx {
        ToolContext::ShopsLogistics => Some(RAIL_TOOLTIP_SHOPS_LOGISTICS),
        _ => None,
    }
}

pub const PICKER_INDUSTRY_LEAD: &str = "Place each step separately — power adds on the grid.";
pub const PICKER_INDUSTRY_OTHER: &str = "Other industry";
pub const PICKER_GENERIC_FACTORY: &str = "Generic factory";
pub const PICKER_GENERIC_DEPOT: &str = "Generic depot";
pub const PICKER_EMPTY_CATEGORY: &str = "○ No tools in this category";
pub const PICKER_LOADING: &str = "• Loading build catalog…";
pub const PICKER_ERROR_CATALOG: &str = "× Catalog unavailable";

pub const PICKER_DEFENSE_LEAD: &str =
    "Poured walls or staged deployables — demolish is separate.";
pub const PICKER_SECTION_WALLS: &str = "Walls";
pub const PICKER_SECTION_TRENCHES: &str = "Trenches";
pub const PICKER_SECTION_FORTIFICATION: &str = "Fortification";
pub const PICKER_SECTION_DEPLOYABLES: &str = "Deployables";
pub const PICKER_ROW_DEFENSIVE_WALL: &str = "Defensive wall";
pub const PICKER_ROW_CAPTION_DEFENSIVE_WALL: &str = "Poured concrete";
pub const PICKER_ROW_TRENCH_LINE: &str = "Trench line";
pub const PICKER_ROW_BUNKER: &str = "Bunker";
pub const PICKER_ROW_DRAGON_TEETH: &str = "Dragon's teeth";
pub const PICKER_ROW_CAPTION_DRAGON_TEETH: &str = "Heavy · staged stock required";
pub const PICKER_ROW_MINEFIELD: &str = "Minefield";
pub const PICKER_ROW_CAPTION_MINEFIELD: &str = "Light · staged stock required";
pub const PICKER_ROW_DEMOLISH: &str = "Demolish";
pub const PICKER_DEFENSE_FOOTER_HINT: &str =
    "Two clicks to place · stock gates commit · Ctrl rotate · Shift size";

pub const TRAY_DEFENSE_PREVIEW: &str = "Click map to lock";
pub const TRAY_DEFENSE_ADJUST_VALID: &str = "Place";
pub const TRAY_DEFENSE_ADJUST_INVALID: &str = "Cannot place";
pub const TRAY_DEMOLISH_ARMED: &str = "LMB: pick target · Confirm: demolish";
pub const TRAY_DEPLOYABLE_STOCK_EMPTY: &str =
    "No staged stock — manufacture and haul first";

pub const REASON_INSUFFICIENT_CONCRETE: &str = "insufficient concrete";
pub const REASON_INSUFFICIENT_STAGED: &str = "insufficient staged stock";
pub const REASON_STOCK_IN_TRANSIT: &str = "stock still in transit";

pub const HINT_DEFENSIVE_WALL: &str = "Defensive wall — poured concrete on place";
pub const HINT_DRAGON_TEETH: &str = "Dragon's teeth — needs staged heavy units";
pub const HINT_MINEFIELD: &str = "Minefield — needs staged mine units";

pub const POWER_LIGHT: &str = "ϟ light";
pub const POWER_MEDIUM: &str = "ϟ medium";
pub const POWER_HEAVY: &str = "ϟ heavy";
pub const POWER_GRID: &str = "■ grid";

pub const TRAY_BUILD_TAB: &str = "Build";
pub const TRAY_LEGEND_TITLE: &str = "Site stub";
pub const TRAY_LEGEND_FOOTPRINT: &str = "Green — building footprint";
pub const TRAY_LEGEND_YARD: &str = "Dashed — yard / rail / park";
pub const TRAY_STAGING_TITLE: &str = "Staged placement";
pub const TRAY_STAGING_EMPTY: &str = "○ No staged placements";
pub const TRAY_QUEUE_TITLE: &str = "Pending queue";
pub const TRAY_QUEUE_EMPTY: &str = "○ Queue empty";
pub const TRAY_PEEK_MODIFIERS: &str = "Ctrl rotate · Shift scale";

fn key_word(code: KeyCode) -> String {
    let raw = format!("{code:?}");
    raw.strip_prefix("Key").unwrap_or(&raw).to_string()
}

/// Controls the active tool's input handler actually reads.
#[must_use]
pub fn tray_tool_hints(tool: BuildTool, locked: bool, bindings: &InputBindings) -> Option<String> {
    match tool {
        BuildTool::Building(_) | BuildTool::Defense(_) => {
            let rotate = key_word(bindings.rotate_build_ghost);
            let mirror = key_word(bindings.mirror_build_ghost);
            if locked {
                Some(format!("{rotate} rotate · {mirror} mirror · {TRAY_PEEK_MODIFIERS}"))
            } else {
                Some(format!("{rotate} rotate · {mirror} mirror"))
            }
        }
        BuildTool::Road(_) | BuildTool::Rail(_) => {
            Some("Click add point · Shift straight · Esc cancel".into())
        }
        BuildTool::PowerLine(_) => Some("Click place node · Enter build · Esc cancel".into()),
        BuildTool::Demolish => Some(TRAY_DEMOLISH_ARMED.into()),
        BuildTool::Zone(_) | BuildTool::Lot | BuildTool::Firebreak | BuildTool::ClearLand | BuildTool::LandWork(_) => {
            Some("Drag or click the map · Esc cancel".into())
        }
        BuildTool::FireCall => Some("Click where the engines go · Esc cancel".into()),
        BuildTool::None => None,
    }
}

pub const ROAD_SHEET_HINT_INPUT: &str =
    "Click: start / bend · double-click, Enter or click a road: finish · Backspace / RMB: undo point · Esc: cancel · Shift: straight 15° · G: route round slopes · T: bridge type";
pub const ROAD_SHEET_BUILD: &str = "Build";
pub const ROAD_SHEET_CANCEL: &str = "Cancel";
pub const ROAD_SHEET_UPGRADE: &str = "Upgrade nearest segment";

#[must_use]
pub fn defense_preview_strip(row_label: &str) -> String {
    format!("{TRAY_DEFENSE_PREVIEW} {row_label}")
}

#[must_use]
pub fn defense_adjust_valid_strip(row_label: &str) -> String {
    format!("{TRAY_DEFENSE_ADJUST_VALID} {row_label} — click map again")
}

#[must_use]
pub fn defense_adjust_invalid_strip(reason: &str) -> String {
    format!("{TRAY_DEFENSE_ADJUST_INVALID} — {reason}")
}

#[must_use]
pub fn human_chain_label(chain_id: &str) -> String {
    match chain_id {
        "concrete_portland" => "Concrete (Portland)".to_string(),
        "concrete_geopolymer" => "Concrete (Geopolymer)".to_string(),
        "aluminum_primary" => "Aluminum primary".to_string(),
        "construction_materials" => "Construction materials".to_string(),
        "uas_assembly" => "UAS assembly".to_string(),
        "missile_assembly" => "Missile assembly".to_string(),
        other => other.replace('_', " "),
    }
}

#[must_use]
pub fn power_tier_compact(power: f32) -> &'static str {
    if power >= 80.0 {
        POWER_HEAVY
    } else if power >= 20.0 {
        POWER_MEDIUM
    } else {
        POWER_LIGHT
    }
}

#[must_use]
pub fn tray_queue_summary(n: usize, first_label: &str) -> String {
    if n == 0 {
        TRAY_QUEUE_EMPTY.to_string()
    } else {
        format!("{n} pending · {first_label}")
    }
}

/// Sim tray Build tab. Idle copy stays the shipped queue line.
/// A subject names the footprint (`design_build_place_feel_v1.md`).
#[must_use]
pub fn tray_build_status_line(
    pending: usize,
    unapproved: usize,
    subject: Option<&str>,
    locked: bool,
    snap: Option<&str>,
    tool: BuildTool,
    bindings: &InputBindings,
) -> String {
    let ready = pending.saturating_sub(unapproved);
    let Some(name) = subject.map(str::trim).filter(|s| !s.is_empty()) else {
        if pending == 0 {
            return "Choose a building from the rail".into();
        }
        return format!("Build queue {pending} ({ready} ready)");
    };
    let state = if matches!(tool, BuildTool::Demolish) {
        "pick a target"
    } else if tool.uses_two_click_place() && locked {
        "locked footprint"
    } else if tool.uses_two_click_place() {
        "follows cursor"
    } else {
        "active"
    };
    let mut line = format!("{name} · {state}");
    if let Some(hints) = tray_tool_hints(tool, locked && tool.uses_two_click_place(), bindings) {
        line.push_str(" · ");
        line.push_str(&hints);
    }
    if pending > 0 {
        line.push_str(&format!(" · queue {pending} ({ready} ready)"));
    }
    if let Some(hint) = snap.map(str::trim).filter(|s| !s.is_empty()) {
        line.push_str(" · ");
        if !hint.to_ascii_lowercase().starts_with("snap") {
            line.push_str("Snap · ");
        }
        line.push_str(hint);
    }
    line
}

#[cfg(test)]
mod place_feel_tests {
    use super::*;
    use crate::construction::ToolContext;

    #[test]
    fn idle_tray_line_stays_queue_copy() {
        let bindings = crate::gui::InputBindings::default();
        assert_eq!(
            tray_build_status_line(0, 0, None, false, None, BuildTool::None, &bindings),
            "Choose a building from the rail"
        );
        let line = tray_build_status_line(2, 1, None, false, None, BuildTool::None, &bindings);
        assert_eq!(line, "Build queue 2 (1 ready)");
    }

    #[test]
    fn armed_tray_names_subject_lock_and_snap() {
        let bindings = crate::gui::InputBindings::default();
        let building = BuildTool::Building(crate::construction::BuildingArchetypeId::Factory);
        let locked = tray_build_status_line(0, 0, Some("Victorian row"), true, Some("grid"), building, &bindings);
        assert!(locked.contains("Victorian row"));
        assert!(locked.contains("locked footprint"));
        assert!(locked.contains("Snap · grid"));
        assert!(locked.contains(TRAY_PEEK_MODIFIERS));
        assert!(!locked.contains("queue 0"));
        let open = tray_build_status_line(0, 0, Some("Street"), false, Some("Snap joint"), building, &bindings);
        assert!(open.contains("follows cursor"));
        assert!(open.contains("Snap joint"));
        assert!(!open.contains("Snap · Snap"));
        assert!(!open.contains(TRAY_PEEK_MODIFIERS), "scale waits for the lock: {open}");
    }

    #[test]
    fn tool_hints_follow_the_handler_not_the_label() {
        let mut bindings = crate::gui::InputBindings::default();
        bindings.rotate_build_ghost = KeyCode::KeyT;
        let building = BuildTool::Building(crate::construction::BuildingArchetypeId::Factory);
        let road = tray_build_status_line(
            0, 0, Some("Factory"), false, Some("joint"), BuildTool::Road(crate::infrastructure::RoadTier::Gravel), &bindings,
        );
        assert!(road.contains("Shift straight"), "{road}");
        assert!(!road.contains("rotate"), "{road}");
        assert!(road.contains("Snap · joint") || road.contains("joint"), "{road}");
        let power = tray_build_status_line(
            0, 0, Some("Power line"), false, None, BuildTool::PowerLine(crate::infrastructure::VoltageClass::Medium), &bindings,
        );
        assert!(power.contains("Enter build"), "{power}");
        assert!(!power.contains(TRAY_PEEK_MODIFIERS), "{power}");
        let demolish = tray_build_status_line(0, 0, Some("Demolish"), true, None, BuildTool::Demolish, &bindings);
        assert!(demolish.contains("pick a target"), "{demolish}");
        assert!(!demolish.contains("locked footprint"), "{demolish}");
        assert!(!demolish.contains("rotate"), "{demolish}");
        let turned = tray_build_status_line(0, 0, Some("Works"), false, None, building, &bindings);
        assert!(turned.contains("T rotate"), "{turned}");
    }

    #[test]
    fn rail_player_labels_are_words_for_existing_tools() {
        assert_eq!(rail_player_label(ToolContext::Roads), "Roads");
        assert_eq!(rail_player_label(ToolContext::Rail), "Rail");
        assert_eq!(rail_player_label(ToolContext::Utilities), "Power");
        assert_eq!(rail_player_label(ToolContext::Industry), "Industry");
        assert_eq!(rail_player_label(ToolContext::Civil), "Zones");
        assert_eq!(rail_player_label(ToolContext::Military), "Defense");
        assert_eq!(rail_player_label(ToolContext::Ecology), "Ecology");
        assert_eq!(rail_player_label(ToolContext::ShopsLogistics), "Shops and logistics");
        assert_eq!(rail_slot_text(ToolContext::ShopsLogistics), "⌂ Shops and logistics");
        assert_eq!(rail_slot_text(ToolContext::Ecology), "Ecology");
        assert!(rail_slot_tooltip(ToolContext::ShopsLogistics).is_some_and(|t| t.contains("warehouses")));
        assert!(!rail_player_label(ToolContext::Roads).chars().all(|c| c.is_ascii_uppercase()));
    }
}

/// Catalog or defense name for tray and strip. Generic "building" is not a subject.
#[must_use]
pub fn active_place_subject(tool: &ActiveBuildTool) -> Option<String> {
    if let Some(intent) = tool.building_intent.as_ref() {
        let name = intent.label.trim();
        if !name.is_empty() {
            return Some(name.to_string());
        }
    }
    match tool.tool {
        BuildTool::Defense(kind) => Some(kind.player_label().to_string()),
        BuildTool::Road(tier) => Some(tier.label().to_string()),
        BuildTool::Rail(_) => Some("Rail".to_string()),
        BuildTool::PowerLine(_) => Some("Power line".to_string()),
        BuildTool::Firebreak => Some("Firebreak".to_string()),
        BuildTool::Lot => Some("Truck lot".to_string()),
        BuildTool::ClearLand => Some(PICKER_ROW_CLEAR_AREA.to_string()),
        BuildTool::LandWork(t) => Some(t.label().to_string()),
        BuildTool::FireCall => Some("Fire engines".to_string()),
        BuildTool::Demolish => Some("Demolish".to_string()),
        BuildTool::Zone(_) => Some("Zone".to_string()),
        BuildTool::Building(_) | BuildTool::None => None,
    }
}
