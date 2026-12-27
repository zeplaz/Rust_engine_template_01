//! Component rules of authored equipment pieces (EQ-RULES, decision EQ-PARTS).
//!
//! `equipment_components_v1.ron` lists, per kit family and piece kind, the components a piece is
//! made of: one of five shared roles each, with a box on the piece, toughness, share of health,
//! repair time and bill. A piece kind without a row keeps whole-piece health.
//!
//! Data and loading only: [`EquipmentComponentsTable`] is inserted as a resource and nothing reads
//! it yet. The simulation never reads the kit art files; [`validate`] takes piece sizes and port
//! names as plain data, and a test feeds it from the kit book to hold the two lists together.
//! Reads like the vehicle part rules (`combat::formation_parts::PartsParams`), but the rows differ
//! (boxes, shares and bills against hit weights), so no code is shared.

use std::collections::BTreeMap;

use bevy::prelude::*;
use serde::Deserialize;

/// Repo-relative path of the component rules.
pub const EQUIPMENT_COMPONENTS_RON: &str = "assets/configs/construction/equipment_components_v1.ron";

const EMBEDDED: &str = include_str!("../../assets/configs/construction/equipment_components_v1.ron");

/// Side of one footprint bay in metres (kit convention).
pub const BAY_M: f32 = 4.0;
const SHARE_TOLERANCE: f32 = 1e-3;
const BOX_TOLERANCE_M: f32 = 1e-3;

/// What a component does for its piece. The five roles are shared by every piece kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ComponentRole {
    /// Shell that holds the process. Exactly one per piece.
    Body,
    /// What moves or heats the contents: pumps, fans, burners, motors.
    Drive,
    Controls,
    /// One per port of the piece, named as the port.
    Connection,
    /// What the piece stands on.
    Support,
}

impl ComponentRole {
    pub const ALL: [Self; 5] = [Self::Body, Self::Drive, Self::Controls, Self::Connection, Self::Support];

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Body => "Body",
            Self::Drive => "Drive",
            Self::Controls => "Controls",
            Self::Connection => "Connection",
            Self::Support => "Support",
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.name() == name)
    }
}

/// Axis-aligned box in metres in the piece's own unrotated frame: origin at the footprint corner,
/// z up from the piece base.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct ComponentBox {
    pub min: (f32, f32, f32),
    pub max: (f32, f32, f32),
}

/// Material to rebuild a component from lost. Same stock the equipment repair jobs draw on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
pub struct ComponentBill {
    #[serde(default)]
    pub steel: f32,
    #[serde(default)]
    pub machinery: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ComponentRule {
    pub role: ComponentRole,
    /// A connection carries its port id. Other roles may leave it empty.
    pub name: String,
    pub box_m: ComponentBox,
    /// Damage divisor; 1.0 takes damage as the whole piece does.
    pub toughness: f32,
    /// Part of the piece's health. A piece's shares sum to one.
    pub share: f32,
    pub repair_s: f32,
    pub bill: ComponentBill,
}

impl ComponentRule {
    /// How reports and errors call the component: its name, or its role when unnamed.
    #[must_use]
    pub fn label(&self) -> &str {
        if self.name.is_empty() {
            self.role.name()
        } else {
            &self.name
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PieceComponents {
    pub piece_id: String,
    pub components: Vec<ComponentRule>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FamilyComponents {
    pub family: String,
    pub pieces: Vec<PieceComponents>,
}

/// Component rules by kit family. Piece kinds without a row have no components.
#[derive(Resource, Clone, Debug, PartialEq)]
pub struct EquipmentComponentsTable {
    /// Health permille under which a component counts as lost.
    pub lost_below: u16,
    pub families: Vec<FamilyComponents>,
}

impl Default for EquipmentComponentsTable {
    fn default() -> Self {
        parse_equipment_components(EMBEDDED)
            .expect("embedded equipment_components_v1.ron must parse (studio_equipment_parts tests guard this)")
    }
}

impl EquipmentComponentsTable {
    #[must_use]
    pub fn piece(&self, piece_id: &str) -> Option<&PieceComponents> {
        self.families.iter().flat_map(|f| &f.pieces).find(|p| p.piece_id == piece_id)
    }

    /// Rules that need no piece sizes: what the runtime load can refuse on its own.
    #[must_use]
    pub fn issues(&self) -> Vec<String> {
        let mut issues = Vec::new();
        if !(1..1000).contains(&self.lost_below) {
            issues.push(format!("lost_below must be in 1..=999 permille, got {}", self.lost_below));
        }
        let mut seen: Vec<&str> = Vec::new();
        for family in &self.families {
            for piece in &family.pieces {
                let at = format!("family {} piece {}", family.family, piece.piece_id);
                if seen.contains(&piece.piece_id.as_str()) {
                    issues.push(format!("{at}: listed twice"));
                }
                seen.push(&piece.piece_id);
                piece_issues(&at, piece, &mut issues);
            }
        }
        issues
    }
}

fn piece_issues(at: &str, piece: &PieceComponents, issues: &mut Vec<String>) {
    let bodies = piece.components.iter().filter(|c| c.role == ComponentRole::Body).count();
    if bodies != 1 {
        issues.push(format!("{at}: needs exactly one Body, has {bodies}"));
    }
    let total: f32 = piece.components.iter().map(|c| c.share).sum();
    if (total - 1.0).abs() > SHARE_TOLERANCE {
        issues.push(format!("{at}: shares sum to {total}, must sum to 1"));
    }
    for (i, c) in piece.components.iter().enumerate() {
        let label = c.label();
        if piece.components[..i].iter().any(|o| o.label() == label) {
            issues.push(format!("{at} component {label}: listed twice"));
        }
        if c.role == ComponentRole::Connection && c.name.is_empty() {
            issues.push(format!("{at} component {label}: a Connection must be named as its port"));
        }
        let ok = |v: f32| v.is_finite() && v > 0.0;
        if !(ok(c.toughness) && ok(c.share) && ok(c.repair_s)) {
            issues.push(format!("{at} component {label}: toughness, share and repair_s must be > 0"));
        }
        if !(c.bill.steel.is_finite() && c.bill.steel >= 0.0 && c.bill.machinery.is_finite() && c.bill.machinery >= 0.0)
        {
            issues.push(format!("{at} component {label}: bill amounts must be >= 0"));
        }
        let (lo, hi) = (c.box_m.min, c.box_m.max);
        let spans = [(lo.0, hi.0), (lo.1, hi.1), (lo.2, hi.2)];
        if !spans.iter().all(|(a, b)| a.is_finite() && b.is_finite() && a < b) {
            issues.push(format!("{at} component {label}: box min must be below max on every axis"));
        }
    }
}

/// Size and ports of a piece kind as the kit book has them. Plain data, so the simulation does
/// not depend on the art files.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PieceSize {
    pub footprint_bays: (u32, u32),
    pub height_m: f32,
    pub ports: Vec<String>,
}

/// Every rule a designer edit can break, checked against the piece sizes. Each issue names the
/// family, the piece and, where it applies, the component.
#[must_use]
pub fn validate(table: &EquipmentComponentsTable, sizes: &BTreeMap<String, PieceSize>) -> Vec<String> {
    let mut issues = table.issues();
    for family in &table.families {
        for piece in &family.pieces {
            let at = format!("family {} piece {}", family.family, piece.piece_id);
            let Some(size) = sizes.get(&piece.piece_id) else {
                issues.push(format!("{at}: unknown piece id (not in the kit book)"));
                continue;
            };
            let limit = (size.footprint_bays.0 as f32 * BAY_M, size.footprint_bays.1 as f32 * BAY_M, size.height_m);
            for c in &piece.components {
                let label = c.label();
                let (lo, hi) = (c.box_m.min, c.box_m.max);
                let inside = [(lo.0, hi.0, limit.0), (lo.1, hi.1, limit.1), (lo.2, hi.2, limit.2)]
                    .iter()
                    .all(|(a, b, m)| *a >= -BOX_TOLERANCE_M && *b <= m + BOX_TOLERANCE_M);
                if !inside {
                    issues.push(format!(
                        "{at} component {label}: box {lo:?}..{hi:?} is outside the piece ({} x {} x {} m)",
                        limit.0, limit.1, limit.2
                    ));
                }
                if c.role == ComponentRole::Connection && !c.name.is_empty() && !size.ports.contains(&c.name) {
                    issues.push(format!("{at} component {label}: Connection has no matching port"));
                }
            }
            for port in &size.ports {
                let has = piece.components.iter().any(|c| c.role == ComponentRole::Connection && &c.name == port);
                if !has {
                    issues.push(format!("{at}: port {port} has no Connection"));
                }
            }
        }
    }
    issues
}

// File shape. The role is read as text so an unknown one is reported with its family and piece.
#[derive(Deserialize)]
struct TableFile {
    lost_below: u16,
    families: Vec<FamilyFile>,
}

#[derive(Deserialize)]
struct FamilyFile {
    family: String,
    pieces: Vec<PieceFile>,
}

#[derive(Deserialize)]
struct PieceFile {
    piece_id: String,
    components: Vec<ComponentFile>,
}

#[derive(Deserialize)]
struct ComponentFile {
    role: RoleName,
    #[serde(default)]
    name: String,
    box_m: ComponentBox,
    toughness: f32,
    share: f32,
    repair_s: f32,
    #[serde(default)]
    bill: ComponentBill,
}

/// A role as written in the file (`Body`, bare like an enum variant).
struct RoleName(String);

impl<'de> Deserialize<'de> for RoleName {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        use serde::de::{EnumAccess, VariantAccess};

        /// The variant word, whatever it is.
        struct Word(String);
        impl<'de> Deserialize<'de> for Word {
            fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                struct WordVisitor;
                impl serde::de::Visitor<'_> for WordVisitor {
                    type Value = Word;
                    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                        f.write_str("a component role")
                    }
                    fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<Word, E> {
                        Ok(Word(v.to_owned()))
                    }
                }
                deserializer.deserialize_identifier(WordVisitor)
            }
        }

        struct RoleVisitor;
        impl<'de> serde::de::Visitor<'de> for RoleVisitor {
            type Value = RoleName;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a component role")
            }
            fn visit_enum<A: EnumAccess<'de>>(self, data: A) -> Result<RoleName, A::Error> {
                let (word, variant) = data.variant::<Word>()?;
                variant.unit_variant()?;
                Ok(RoleName(word.0))
            }
        }
        const ROLES: &[&str] = &["Body", "Drive", "Controls", "Connection", "Support"];
        deserializer.deserialize_enum("ComponentRole", ROLES, RoleVisitor)
    }
}

/// Parse the rules text. Refuses an unknown role, naming family, piece and component.
pub fn parse_equipment_components(text: &str) -> Result<EquipmentComponentsTable, String> {
    let file: TableFile = ron::from_str(text).map_err(|e| format!("equipment components RON parse: {e}"))?;
    let mut families = Vec::with_capacity(file.families.len());
    for family in file.families {
        let mut pieces = Vec::with_capacity(family.pieces.len());
        for piece in family.pieces {
            let mut components = Vec::with_capacity(piece.components.len());
            for (i, c) in piece.components.into_iter().enumerate() {
                let Some(role) = ComponentRole::from_name(&c.role.0) else {
                    let label = if c.name.is_empty() { format!("#{}", i + 1) } else { c.name };
                    return Err(format!(
                        "family {} piece {} component {label}: unknown role {} (Body, Drive, Controls, Connection, Support)",
                        family.family, piece.piece_id, c.role.0
                    ));
                };
                components.push(ComponentRule {
                    role,
                    name: c.name,
                    box_m: c.box_m,
                    toughness: c.toughness,
                    share: c.share,
                    repair_s: c.repair_s,
                    bill: c.bill,
                });
            }
            pieces.push(PieceComponents { piece_id: piece.piece_id, components });
        }
        families.push(FamilyComponents { family: family.family, pieces });
    }
    Ok(EquipmentComponentsTable { lost_below: file.lost_below, families })
}

/// Parse and apply the rules that need no piece sizes.
pub fn parse_checked_equipment_components(text: &str) -> Result<EquipmentComponentsTable, String> {
    let table = parse_equipment_components(text)?;
    let issues = table.issues();
    if issues.is_empty() {
        Ok(table)
    } else {
        Err(issues.join("; "))
    }
}

/// Runtime load: disk table when present and valid, else the compiled-in default (with the error).
#[must_use]
pub fn load_equipment_components() -> (EquipmentComponentsTable, Option<String>) {
    let loaded = std::fs::read_to_string(EQUIPMENT_COMPONENTS_RON)
        .map_err(|e| e.to_string())
        .and_then(|text| parse_checked_equipment_components(&text));
    match loaded {
        Ok(table) => (table, None),
        Err(e) => (EquipmentComponentsTable::default(), Some(format!("{EQUIPMENT_COMPONENTS_RON}: {e}"))),
    }
}

/// Startup insert for the construction plugin. A table already present (tests) is kept.
pub fn insert_equipment_components(app: &mut App) {
    if app.world().contains_resource::<EquipmentComponentsTable>() {
        return;
    }
    let (table, err) = load_equipment_components();
    if let Some(e) = err {
        warn!("equipment components: using compiled-in default ({e})");
    }
    app.insert_resource(table);
}

#[cfg(test)]
mod studio_equipment_parts_tests {
    use super::*;
    use crate::render::pixel_world::equipment_kits::EquipmentKitBook;

    fn rule(role: ComponentRole, name: &str, share: f32) -> ComponentRule {
        ComponentRule {
            role,
            name: name.to_owned(),
            box_m: ComponentBox { min: (0.0, 0.0, 0.0), max: (1.0, 1.0, 1.0) },
            toughness: 1.0,
            share,
            repair_s: 60.0,
            bill: ComponentBill { steel: 1.0, machinery: 0.0 },
        }
    }

    /// One 1x1 bay piece, 3 m tall, port `out`: body, support and the connection.
    fn good() -> (EquipmentComponentsTable, BTreeMap<String, PieceSize>) {
        let piece = PieceComponents {
            piece_id: "test_tank".into(),
            components: vec![
                rule(ComponentRole::Body, "", 0.7),
                rule(ComponentRole::Support, "", 0.2),
                rule(ComponentRole::Connection, "out", 0.1),
            ],
        };
        let table = EquipmentComponentsTable {
            lost_below: 250,
            families: vec![FamilyComponents { family: "test_family".into(), pieces: vec![piece] }],
        };
        let size = PieceSize { footprint_bays: (1, 1), height_m: 3.0, ports: vec!["out".into()] };
        (table, BTreeMap::from([("test_tank".to_owned(), size)]))
    }

    fn components(table: &mut EquipmentComponentsTable) -> &mut Vec<ComponentRule> {
        &mut table.families[0].pieces[0].components
    }

    /// Exactly one issue, naming family and piece and holding every given word.
    fn assert_refused(table: &EquipmentComponentsTable, sizes: &BTreeMap<String, PieceSize>, words: &[&str]) {
        let issues = validate(table, sizes);
        assert_eq!(issues.len(), 1, "{issues:?}");
        for word in ["family test_family", "piece test_tank"].iter().chain(words) {
            assert!(issues[0].contains(word), "`{word}` missing in: {}", issues[0]);
        }
    }

    fn kit_sizes() -> BTreeMap<String, PieceSize> {
        let book = EquipmentKitBook::load_default();
        assert!(book.errors.is_empty(), "{:?}", book.errors);
        book.pieces
            .iter()
            .map(|(id, p)| {
                let size = PieceSize {
                    footprint_bays: p.footprint_bays,
                    height_m: p.game_height_m,
                    ports: p.ports.iter().map(|port| port.id.clone()).collect(),
                };
                (id.clone(), size)
            })
            .collect()
    }

    #[test]
    fn a_sound_table_has_no_issues() {
        let (table, sizes) = good();
        assert_eq!(validate(&table, &sizes), Vec::<String>::new());
    }

    #[test]
    fn embedded_default_parses_and_passes_its_own_rules() {
        let table = parse_checked_equipment_components(EMBEDDED).expect("embedded table");
        assert_eq!(table, EquipmentComponentsTable::default());
        assert!((1..1000).contains(&table.lost_below));
        assert_eq!(table.families[0].family, "refinery", "refinery comes first");
        assert!(table.piece("cdu_column").is_some());
        assert!(table.piece("no_such_piece").is_none());
    }

    #[test]
    fn shipped_file_matches_kit_book_sizes_and_ports() {
        let text = std::fs::read_to_string(EQUIPMENT_COMPONENTS_RON).expect("shipped file");
        let table = parse_equipment_components(&text).expect("shipped file parses");
        let sizes = kit_sizes();
        assert_eq!(validate(&table, &sizes), Vec::<String>::new());

        // Every piece of the shipped refinery kit and of the common kit is listed.
        let listed = |family: &str| -> Vec<&str> {
            let row = table.families.iter().find(|f| f.family == family).expect("family row");
            row.pieces.iter().map(|p| p.piece_id.as_str()).collect()
        };
        for file in ["refinery", "common"] {
            let kit = std::fs::read_to_string(format!("assets/configs/buildings/process_kits/{file}.ron")).unwrap();
            let ids: Vec<&str> = kit
                .lines()
                .filter_map(|l| l.trim().strip_prefix("piece_id: \"")?.strip_suffix("\","))
                .collect();
            assert!(!ids.is_empty());
            assert_eq!(listed(file), ids, "{file} pieces, in kit order");
        }
        let count: usize = table.families.iter().flat_map(|f| &f.pieces).map(|p| p.components.len()).sum();
        assert!(count > 0);
    }

    #[test]
    fn refuses_unknown_role_naming_the_piece() {
        let text = r#"(lost_below: 250, families: [(family: "test_family", pieces: [(piece_id: "test_tank", components: [
            (role: Body, box_m: (min: (0.0, 0.0, 0.0), max: (1.0, 1.0, 1.0)), toughness: 1.0, share: 0.9, repair_s: 60.0),
            (role: Gearbox, name: "spare", box_m: (min: (0.0, 0.0, 0.0), max: (1.0, 1.0, 1.0)), toughness: 1.0, share: 0.1, repair_s: 60.0),
        ])])])"#;
        let err = parse_equipment_components(text).expect_err("unknown role");
        for word in ["family test_family", "piece test_tank", "component spare", "unknown role Gearbox"] {
            assert!(err.contains(word), "`{word}` missing in: {err}");
        }
    }

    #[test]
    fn refuses_box_outside_footprint() {
        let (mut table, sizes) = good();
        components(&mut table)[1].box_m.max.0 = 4.5;
        assert_refused(&table, &sizes, &["component Support", "outside the piece"]);
    }

    #[test]
    fn refuses_box_above_piece_height() {
        let (mut table, sizes) = good();
        components(&mut table)[0].box_m.max.2 = 3.2;
        assert_refused(&table, &sizes, &["component Body", "outside the piece"]);
    }

    #[test]
    fn refuses_box_with_min_above_max() {
        let (mut table, sizes) = good();
        components(&mut table)[0].box_m.min.1 = 2.0;
        assert_refused(&table, &sizes, &["component Body", "min must be below max"]);
    }

    #[test]
    fn refuses_shares_not_summing_to_one() {
        let (mut table, sizes) = good();
        components(&mut table)[0].share = 0.6;
        assert_refused(&table, &sizes, &["shares sum to"]);
        // Inside the tolerance is accepted.
        components(&mut table)[0].share = 0.7004;
        assert!(validate(&table, &sizes).is_empty());
    }

    #[test]
    fn refuses_connection_without_matching_port() {
        let (mut table, mut sizes) = good();
        sizes.get_mut("test_tank").unwrap().ports.push("drain".into());
        components(&mut table).push(rule(ComponentRole::Connection, "vent", 0.05));
        components(&mut table).push(rule(ComponentRole::Connection, "drain", 0.05));
        components(&mut table)[0].share = 0.6;
        assert_refused(&table, &sizes, &["component vent", "no matching port"]);
    }

    #[test]
    fn refuses_port_without_connection() {
        let (mut table, sizes) = good();
        components(&mut table).pop();
        components(&mut table)[0].share = 0.8;
        assert_refused(&table, &sizes, &["port out has no Connection"]);
    }

    #[test]
    fn refuses_unnamed_connection() {
        let (mut table, mut sizes) = good();
        sizes.get_mut("test_tank").unwrap().ports.clear();
        components(&mut table)[2].name.clear();
        assert_refused(&table, &sizes, &["component Connection", "must be named as its port"]);
    }

    #[test]
    fn refuses_two_bodies() {
        let (mut table, sizes) = good();
        components(&mut table)[1] = rule(ComponentRole::Body, "second_shell", 0.2);
        assert_refused(&table, &sizes, &["exactly one Body, has 2"]);
    }

    #[test]
    fn refuses_no_body() {
        let (mut table, sizes) = good();
        components(&mut table)[0].role = ComponentRole::Drive;
        assert_refused(&table, &sizes, &["exactly one Body, has 0"]);
    }

    #[test]
    fn refuses_unknown_piece_id() {
        let (table, _) = good();
        assert_refused(&table, &BTreeMap::new(), &["unknown piece id"]);
    }

    #[test]
    fn refuses_a_component_listed_twice() {
        let (mut table, sizes) = good();
        components(&mut table)[0].share = 0.5;
        components(&mut table).push(rule(ComponentRole::Support, "", 0.2));
        assert_refused(&table, &sizes, &["component Support", "listed twice"]);
    }

    #[test]
    fn refuses_a_piece_listed_twice_and_bad_figures() {
        let (mut table, sizes) = good();
        let copy = table.families[0].pieces[0].clone();
        table.families[0].pieces.push(copy);
        assert_refused(&table, &sizes, &["listed twice"]);

        let (mut table, sizes) = good();
        components(&mut table)[1].repair_s = 0.0;
        assert_refused(&table, &sizes, &["component Support", "must be > 0"]);

        let (mut table, sizes) = good();
        table.lost_below = 1000;
        let issues = validate(&table, &sizes);
        assert_eq!(issues.len(), 1, "{issues:?}");
        assert!(issues[0].contains("lost_below"));
    }

    #[test]
    fn startup_insert_keeps_a_table_already_present() {
        let mut app = App::new();
        insert_equipment_components(&mut app);
        assert_eq!(app.world().resource::<EquipmentComponentsTable>(), &EquipmentComponentsTable::default());

        let (table, _) = good();
        let mut app = App::new();
        app.insert_resource(table.clone());
        insert_equipment_components(&mut app);
        assert_eq!(app.world().resource::<EquipmentComponentsTable>(), &table);
    }
}
