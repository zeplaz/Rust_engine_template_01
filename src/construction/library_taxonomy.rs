//! Building Library taxonomy and role visibility (CAT-0, LIB-0 rule 5).
//!
//! Menu placement is data: each role row declares `library_subcategory` (`<category>.<sub>`) and
//! `library_visibility`; the order and labels live in `assets/configs/buildings/library_taxonomy.ron`.
//! UI code never decides where a building goes.

use std::path::Path;

use serde::Deserialize;

pub const LIBRARY_TAXONOMY_RON: &str = "assets/configs/buildings/library_taxonomy.ron";

/// Who sees a role in build menus.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LibraryVisibility {
    /// Player build menus (the default for a role row).
    #[default]
    Player,
    /// Editor and test tools only: pilots, mock shapes, draft and copied rows.
    Dev,
    /// Never listed (rows kept for data, such as visual configs).
    Hidden,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LibrarySubcategory {
    pub id: String,
    pub label: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LibraryCategory {
    pub id: String,
    pub label: String,
    pub subcategories: Vec<LibrarySubcategory>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct LibraryTaxonomy {
    pub categories: Vec<LibraryCategory>,
}

impl LibraryTaxonomy {
    /// Parse the taxonomy file; `None` (logged by the caller) when missing or malformed.
    #[must_use]
    pub fn load(path: impl AsRef<Path>) -> Option<Self> {
        let text = std::fs::read_to_string(path).ok()?;
        ron::from_str(&text).ok()
    }

    #[must_use]
    pub fn has_subcategory(&self, id: &str) -> bool {
        self.categories
            .iter()
            .any(|c| c.subcategories.iter().any(|s| s.id == id))
    }

    #[must_use]
    pub fn subcategory_label(&self, id: &str) -> Option<&str> {
        self.categories
            .iter()
            .flat_map(|c| c.subcategories.iter())
            .find(|s| s.id == id)
            .map(|s| s.label.as_str())
    }
}

/// Category part of a `<category>.<sub>` subcategory id.
#[must_use]
pub fn category_of(subcategory: &str) -> &str {
    subcategory.split_once('.').map_or(subcategory, |(c, _)| c)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn taxonomy() -> LibraryTaxonomy {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(LIBRARY_TAXONOMY_RON);
        LibraryTaxonomy::load(path).expect("library_taxonomy.ron parses")
    }

    #[test]
    fn taxonomy_ids_are_prefixed_by_their_category() {
        let tax = taxonomy();
        assert!(!tax.categories.is_empty());
        for c in &tax.categories {
            for s in &c.subcategories {
                assert_eq!(category_of(&s.id), c.id, "{} not under {}", s.id, c.id);
            }
        }
    }

    #[test]
    fn visibility_parses_snake_case() {
        let v: LibraryVisibility = serde_json::from_str("\"dev\"").unwrap();
        assert_eq!(v, LibraryVisibility::Dev);
        assert_eq!(LibraryVisibility::default(), LibraryVisibility::Player);
    }
}
