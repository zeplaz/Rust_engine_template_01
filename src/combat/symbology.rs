//! FC-8 / MP-4 — APP-6-style unit symbology shared by flat map and PixelWorld drapes.
//!
//! Presentation-only: builds a [`UnitSymbol`] from viewer affiliation + [`Formation`].
//! Renderers paint the same frame/icon/status; they never write sim state.

use bevy::prelude::IVec2;

use super::balance::UnitKind;
use super::formation::{Formation, Posture};

/// How the viewer reads the unit relative to their own slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Affiliation {
    Friend,
    Hostile,
    Neutral,
    Unknown,
}

impl Affiliation {
    #[must_use]
    pub fn from_slots(viewer: u8, unit: u8) -> Self {
        if viewer == unit {
            Self::Friend
        } else {
            // Until a relations book is threaded into the painter, non-self = hostile.
            Self::Hostile
        }
    }
}

/// Frame shape for the affiliation (APP-6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SymbolFrame {
    /// Friendly — rectangle.
    Rectangle,
    /// Hostile — diamond.
    Diamond,
    /// Neutral — square.
    Square,
    /// Unknown — quatrefoil (approximated as a fat diamond).
    Quatrefoil,
}

impl SymbolFrame {
    #[must_use]
    pub fn for_affiliation(a: Affiliation) -> Self {
        match a {
            Affiliation::Friend => Self::Rectangle,
            Affiliation::Hostile => Self::Diamond,
            Affiliation::Neutral => Self::Square,
            Affiliation::Unknown => Self::Quatrefoil,
        }
    }
}

/// Visual status overlays on the symbol.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SymbolStatus {
    pub strength: f32,
    pub morale: f32,
    pub dug_in: f32,
    pub engaged: bool,
    pub broken: bool,
    pub attacking: bool,
}

impl SymbolStatus {
    #[must_use]
    pub fn from_formation(f: &Formation) -> Self {
        Self {
            strength: f.strength,
            morale: f.morale,
            dug_in: f.dug_in,
            engaged: f.engaged,
            broken: f.posture == Posture::Retreat,
            attacking: f.posture == Posture::Attack && f.target.is_some(),
        }
    }
}

/// Shared unit symbol contract — both flat and PixelWorld painters read this.
#[derive(Clone, Debug, PartialEq)]
pub struct UnitSymbol {
    pub tile: IVec2,
    pub kind: UnitKind,
    pub affiliation: Affiliation,
    pub frame: SymbolFrame,
    pub faction_slot: u8,
    pub status: SymbolStatus,
    pub target: Option<IVec2>,
}

impl UnitSymbol {
    #[must_use]
    pub fn from_formation(viewer_slot: u8, f: &Formation) -> Self {
        let affiliation = Affiliation::from_slots(viewer_slot, f.faction_slot);
        Self {
            tile: f.tile,
            kind: f.kind,
            affiliation,
            frame: SymbolFrame::for_affiliation(affiliation),
            faction_slot: f.faction_slot,
            status: SymbolStatus::from_formation(f),
            target: f.target,
        }
    }

    #[must_use]
    pub fn friend_frame(&self) -> bool {
        matches!(self.frame, SymbolFrame::Rectangle)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn friend_and_hostile_frames_differ() {
        let f = Formation::new(0, UnitKind::Infantry, IVec2::new(1, 1));
        let friend = UnitSymbol::from_formation(0, &f);
        let mut hostile_f = f.clone();
        hostile_f.faction_slot = 1;
        let hostile = UnitSymbol::from_formation(0, &hostile_f);
        assert_eq!(friend.frame, SymbolFrame::Rectangle);
        assert_eq!(hostile.frame, SymbolFrame::Diamond);
        assert_ne!(friend.frame, hostile.frame);
    }

    #[test]
    fn every_kind_builds_a_symbol() {
        for kind in UnitKind::ALL {
            let f = Formation::new(2, kind, IVec2::ZERO);
            let s = UnitSymbol::from_formation(0, &f);
            assert_eq!(s.kind, kind);
            assert_eq!(s.frame, SymbolFrame::Diamond);
        }
    }

    #[test]
    fn retreat_marks_broken_status() {
        let mut f = Formation::new(0, UnitKind::Armor, IVec2::new(3, 3));
        f.posture = Posture::Retreat;
        f.engaged = true;
        let s = UnitSymbol::from_formation(0, &f);
        assert!(s.status.broken);
        assert!(s.status.engaged);
    }
}
