//! Sizes and kinds of lamp, read from `assets/configs/lighting/lamp_kinds.ron`.
//!
//! A kind is a shape built from parts, a light ([`LampSize`] with factors, and a beam) and the way
//! it is mounted. A new one needs only a row in that file. [`super::lamp_mesh`] draws them, and
//! [`StreetLampStyleBook`](crate::render::pixel_world::street_lamps::StreetLampStyleBook) offers
//! the road kinds to the player. A name that is not in the table is no error here: a road falls
//! back to the plain style of its tier, a Studio light to its plain fixture.
use std::collections::HashSet;
use std::sync::LazyLock;

use bevy::prelude::*;
use serde::Deserialize;

use crate::render::pixel_world::street_lamps::{parse_hex_colour, TIER_STYLES};

/// How big a lamp is and how much light it throws.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum LampSize {
    /// Glows only: it takes none of the real lights of [`super::lamp_pool`].
    Marker,
    /// Signs, wall lamps and other fittings.
    Small,
    /// Street and entrance lamps.
    Normal,
    /// Roof lamps, windows and turning beams.
    Large,
    /// Lights a whole yard.
    Flood,
}

/// Measures of one [`LampSize`]: lengths in tiles, `range` in display units.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LampMeasures {
    pub bulb_half: f32,
    pub halo_r: f32,
    /// Light pool on the ground.
    pub pool_r: f32,
    pub lumens: f32,
    pub range: f32,
}

impl LampSize {
    #[must_use]
    pub fn measures(self) -> LampMeasures {
        let sizes = &lamp_table().sizes;
        match self {
            Self::Marker => sizes.marker,
            Self::Small => sizes.small,
            Self::Normal => sizes.normal,
            Self::Large => sizes.large,
            Self::Flood => sizes.flood,
        }
    }

    /// Whether it gets one of the lights that shine on their surroundings.
    #[must_use]
    pub fn throws_light(self) -> bool {
        self.measures().lumens > 0.0
    }

    /// Size of a Studio light that does not say: an aimed one throws a beam.
    pub(super) fn authored_default(aimed: bool) -> Self {
        if aimed { Self::Large } else { Self::Small }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LampSizes {
    pub marker: LampMeasures,
    pub small: LampMeasures,
    pub normal: LampMeasures,
    pub large: LampMeasures,
    pub flood: LampMeasures,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize)]
pub enum LampTechnology {
    Led,
    Discharge,
}

/// How a technology behaves on a failing and returning supply.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LampRecovery {
    /// Seconds to full light after an outage.
    pub warm_up_s: f32,
    /// How much an unsteady supply shows, 0..1.
    pub flicker: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LampTechnologies {
    pub led: LampRecovery,
    pub discharge: LampRecovery,
}

/// Way a lamp shines, and half the angle of its cone.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LampBeam {
    /// Over the road, or off the wall.
    pub out: f32,
    pub up: f32,
    pub half_angle_deg: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum LampFinish {
    Steel,
    Concrete,
    Dark,
    /// The part that shines, in the colour of the lamp.
    Lit,
}

/// One part, in metres on the axes (out, up, along). `at` is the middle of its underside.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum LampPart {
    Box { at: [f32; 3], size: [f32; 3], finish: LampFinish },
    Round { at: [f32; 3], across: f32, tall: f32, finish: LampFinish },
}

impl LampPart {
    #[must_use]
    pub fn finish(&self) -> LampFinish {
        match *self {
            Self::Box { finish, .. } | Self::Round { finish, .. } => finish,
        }
    }

    /// Lowest and highest corner.
    #[must_use]
    pub fn bounds(&self) -> (Vec3, Vec3) {
        let (at, size) = match *self {
            Self::Box { at, size, .. } => (Vec3::from_array(at), Vec3::from_array(size)),
            Self::Round { at, across, tall, .. } => (Vec3::from_array(at), Vec3::new(across, tall, across)),
        };
        let half = Vec3::new(size.x * 0.5, 0.0, size.z * 0.5);
        (at - half, at + half + Vec3::Y * size.y)
    }
}

/// Where a kind goes, and what only such a lamp needs.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum LampMount {
    /// Stands along a road; the player can pick it.
    Road {
        spacing_m: f32,
        on_from_night: f32,
        colour: String,
        /// Where its light comes from: metres, (out, up, along).
        heads: Vec<[f32; 3]>,
        /// Stands on the median where the road has one (motorways).
        #[serde(default)]
        middle: bool,
    },
    /// Hangs on a wall, by the name in a Studio light's `fixture`.
    Wall,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LampKind {
    /// Saves hold this name: never rename one.
    pub id: String,
    /// What the player reads.
    pub name: String,
    pub size: LampSize,
    pub technology: LampTechnology,
    #[serde(default = "plain")]
    pub brightness: f32,
    #[serde(default = "plain")]
    pub reach: f32,
    #[serde(default = "plain")]
    pub glow: f32,
    #[serde(default)]
    pub beam: Option<LampBeam>,
    pub mount: LampMount,
    pub parts: Vec<LampPart>,
}

fn plain() -> f32 {
    1.0
}

impl LampKind {
    /// Top of the shape (m).
    #[must_use]
    pub fn height_m(&self) -> f32 {
        self.parts.iter().map(|p| p.bounds().1.y).fold(0.0, f32::max)
    }

    #[must_use]
    pub fn on_wall(&self) -> bool {
        matches!(self.mount, LampMount::Wall)
    }

    #[must_use]
    pub fn on_median(&self) -> bool {
        matches!(self.mount, LampMount::Road { middle: true, .. })
    }

    /// Why this row cannot be used.
    fn check(&self) -> Result<(), String> {
        let need = |ok: bool, what: &str| if ok { Ok(()) } else { Err(what.to_string()) };
        need(
            !self.id.is_empty() && self.id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'),
            "id must be lower-case letters, digits and _",
        )?;
        need(!TIER_STYLES.contains(&self.id.as_str()), "id is the name of a plain road style")?;
        need(!self.name.trim().is_empty(), "name is empty")?;
        // A range holds no NaN.
        need((0.05..=5.0).contains(&self.brightness), "brightness must be 0.05 to 5")?;
        need((0.25..=3.0).contains(&self.reach), "reach must be 0.25 to 3")?;
        need((0.0..=3.0).contains(&self.glow), "glow must be 0 to 3")?;
        if let Some(beam) = self.beam {
            need((10.0..=80.0).contains(&beam.half_angle_deg), "beam half_angle_deg must be 10 to 80")?;
            need((-1.0..=1.0).contains(&beam.out) && (-1.0..=1.0).contains(&beam.up), "beam out and up must be -1 to 1")?;
            need(beam.out != 0.0 || beam.up != 0.0, "beam points nowhere")?;
            need(!self.on_wall() || beam.out >= 0.05, "beam out of a Wall kind must be at least 0.05, off the wall")?;
        }
        need(self.parts.iter().any(|p| p.finish() == LampFinish::Lit), "parts need one with finish Lit")?;
        for part in &self.parts {
            let (lo, hi) = part.bounds();
            need(lo.is_finite() && hi.is_finite() && lo.cmplt(hi).all(), "every part must be larger than 0")?;
            need(lo.abs().max(hi.abs()).max_element() <= 40.0, "parts must lie within 40 m")?;
        }
        let LampMount::Road { spacing_m, on_from_night, colour, heads, .. } = &self.mount else {
            return Ok(());
        };
        need((5.0..=200.0).contains(spacing_m), "spacing_m must be 5 to 200")?;
        need((0.0..=1.0).contains(on_from_night), "on_from_night must be 0 to 1")?;
        need(parse_hex_colour(colour).is_some(), "colour must look like #ffd27a")?;
        need(!heads.is_empty(), "a Road kind needs a head")?;
        need(
            heads.iter().flatten().all(|v| (-40.0..=40.0).contains(v)) && heads.iter().all(|h| h[1] > 0.0),
            "heads must lie above the ground, within 40 m",
        )
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LampTable {
    pub sizes: LampSizes,
    pub technologies: LampTechnologies,
    pub kinds: Vec<LampKind>,
}

impl LampTable {
    /// Read and check the table. The error names the line or the row.
    pub fn parse(text: &str) -> Result<Self, String> {
        let table: Self = ron::from_str(text).map_err(|e| e.to_string())?;
        let s = &table.sizes;
        for (name, m) in [("marker", s.marker), ("small", s.small), ("normal", s.normal), ("large", s.large), ("flood", s.flood)] {
            let ok = |v: f32| (0.0..=100_000.0).contains(&v);
            if !(m.bulb_half > 0.0 && [m.bulb_half, m.halo_r, m.pool_r, m.lumens, m.range].into_iter().all(ok)) {
                return Err(format!("size {name}: bulb_half must be above 0 and no value below 0"));
            }
        }
        for (name, t) in [("led", table.technologies.led), ("discharge", table.technologies.discharge)] {
            if !((0.0..=60.0).contains(&t.warm_up_s) && (0.0..=1.0).contains(&t.flicker)) {
                return Err(format!("technology {name}: warm_up_s must be 0 to 60 and flicker 0 to 1"));
            }
        }
        let mut seen = HashSet::new();
        for (i, kind) in table.kinds.iter().enumerate() {
            let named = |why: String| format!("kind {} \"{}\": {why}", i + 1, kind.id);
            kind.check().map_err(named)?;
            if !seen.insert(kind.id.as_str()) {
                return Err(named("its id is used twice".into()));
            }
        }
        Ok(table)
    }

    #[must_use]
    pub fn kind(&self, id: &str) -> Option<&LampKind> {
        self.kinds.iter().find(|k| k.id == id)
    }
}

static TABLE: LazyLock<LampTable> = LazyLock::new(|| {
    LampTable::parse(include_str!("../../../../assets/configs/lighting/lamp_kinds.ron"))
        .unwrap_or_else(|e| panic!("assets/configs/lighting/lamp_kinds.ron: {e}"))
});

/// The checked table of the game.
#[must_use]
pub fn lamp_table() -> &'static LampTable {
    &TABLE
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infrastructure::RoadTier;
    use crate::render::pixel_world::street_lamps::{lamp_style_name, StreetLampStyle, StreetLampStyleBook};

    const ROW: &str = r##"(
        id: "test_lamp", name: "Test", size: Small, technology: Led,
        mount: Road(spacing_m: 20.0, on_from_night: 0.3, colour: "#ffffff", heads: [(0.0, 2.0, 0.0)]),
        parts: [Box(at: (0.0, 0.0, 0.0), size: (0.2, 2.0, 0.2), finish: Lit)],
    )"##;

    fn with_rows(rows: &str) -> Result<LampTable, String> {
        let text = include_str!("../../../../assets/configs/lighting/lamp_kinds.ron");
        LampTable::parse(&text.replacen("kinds: [", &format!("kinds: [{rows},"), 1))
    }

    #[test]
    fn every_row_is_valid_and_every_road_row_can_be_picked() {
        let book = StreetLampStyleBook::default();
        let listed: Vec<&str> = book.ordered().iter().map(|s| s.id.as_str()).collect();
        let road: Vec<&str> = lamp_table().kinds.iter().filter(|k| !k.on_wall()).map(|k| k.id.as_str()).collect();
        assert!(!road.is_empty() && road.len() < lamp_table().kinds.len());
        assert_eq!(listed[TIER_STYLES.len()..], road[..]);
    }

    #[test]
    fn a_new_kind_needs_only_a_row() {
        let table = with_rows(ROW).expect("valid");
        let kind = table.kind("test_lamp").expect("listed");
        let style = StreetLampStyle::of_kind(Box::leak(Box::new(kind.clone()))).expect("a road style");
        assert_eq!((style.spacing_m, style.pole_h_m, style.label()), (20.0, 2.0, "Test"));
    }

    #[test]
    fn a_bad_row_is_refused_by_name() {
        for (from, to, why) in [
            ("size: Small", "size: Small, brightness: 9.0", "brightness"),
            ("(0.2, 2.0, 0.2)", "(0.2, 0.0, 0.2)", "larger than 0"),
            ("finish: Lit", "finish: Steel", "Lit"),
            ("\"#ffffff\"", "\"white\"", "colour"),
            ("[(0.0, 2.0, 0.0)]", "[]", "head"),
            ("\"test_lamp\"", "\"paved\"", "plain road style"),
            ("\"test_lamp\"", "\"town\"", "used twice"),
        ] {
            let error = with_rows(&ROW.replace(from, to)).expect_err(why);
            assert!(error.contains(why) && error.contains("kind "), "{error}");
        }
        assert!(with_rows(&ROW.replace("size: Small", "size: Small, glwo: 1.0")).is_err(), "a misspelt field");
    }

    #[test]
    fn plain_styles_keep_their_look_and_an_unknown_name_falls_back_to_the_road() {
        let book = StreetLampStyleBook::default();
        for (tier, id, height, bulb, spacing) in [
            (RoadTier::Gravel, "gravel", 5.0, 0.06, 40.0),
            (RoadTier::Paved, "paved", 6.0, 0.07, 30.0),
            (RoadTier::Concrete, "concrete", 6.5, 0.07, 28.0),
            (RoadTier::Motorway, "motorway", 8.0, 0.08, 36.0),
        ] {
            let style = book.style(id, tier);
            assert_eq!((style.pole_h_m, style.bulb_half, style.spacing_m), (height, bulb, spacing));
            assert!(style.kind.is_none(), "drawn as a plain post");
            assert_eq!(style.label(), id);
            assert_eq!(book.style("a_kind_from_another_game", tier), StreetLampStyle::for_tier(tier));
        }
        assert_eq!(lamp_style_name("a_kind_from_another_game"), "a_kind_from_another_game");
        assert!(book.style("town", RoadTier::Gravel).kind.is_some());
    }
}
