//! Frontage DTOs construction reads from `frontage.json` (projected local ground plan only).

use serde::Deserialize;

#[derive(Deserialize, Debug, Clone, PartialEq)]
pub struct Cell {
    pub x: u32,
    pub y: u32,
    pub entrance_face: Option<u32>,
    #[serde(default)]
    pub primary: bool,
}

#[derive(Deserialize, Debug, Clone, PartialEq)]
pub struct Frontage {
    pub width: u32,
    pub depth: u32,
    pub cells: Vec<Cell>,
    pub span: Option<u32>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AccessService {
    Pedestrian,
    Vehicle,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AccessPadKind {
    Parking,
    Loading,
}

/// The `access` block of a frontage document. The pure serde view; the Bevy-side validation and
/// placement stays in the main crate's `studio_entrance` adapter.
#[derive(Clone, Debug, Deserialize)]
pub struct AuthoredAccess {
    pub version: u32,
    pub lot: [i32; 4],
    pub doors: Vec<AuthoredDoor>,
    pub ties: Vec<AuthoredTie>,
    pub routes: Vec<AuthoredRoute>,
    pub pads: Vec<AuthoredPad>,
    pub reserved_open: Vec<[i32; 2]>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct AuthoredDoor {
    pub id: String,
    pub x: i32,
    pub y: i32,
    pub face: usize,
    pub span: i32,
    #[serde(default)]
    pub primary: bool,
}

#[derive(Clone, Debug, Deserialize)]
pub struct AuthoredTie {
    pub id: String,
    pub x: i32,
    pub y: i32,
    pub face: usize,
    pub service: AccessService,
    #[serde(default)]
    pub primary: bool,
}

#[derive(Clone, Debug, Deserialize)]
pub struct AuthoredRoute {
    pub id: String,
    pub tie_id: String,
    pub target_id: String,
    pub cells: Vec<[i32; 2]>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct AuthoredPad {
    pub id: String,
    pub kind: AccessPadKind,
    pub cells: Vec<[i32; 2]>,
}

