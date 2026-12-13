//! Colour themes, ported from the original `src/theme.c` (same 12 themes, same order,
//! same RGB values; the table itself is generated into `theme_table.rs`).

use super::theme_table::THEME_TABLE;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb(pub u8, pub u8, pub u8);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThemeColors {
    pub background: Rgb,
    pub foreground: Rgb,
    pub line_number: Rgb,
    pub line_number_bg: Rgb,
    pub current_line: Rgb,
    pub selection: Rgb,
    pub cursor: Rgb,
    pub comment: Rgb,
    pub keyword: Rgb,
    pub string: Rgb,
    pub number: Rgb,
    pub function: Rgb,
    pub type_: Rgb,
    pub operator: Rgb,
    pub preprocessor: Rgb,
    pub tab_bg: Rgb,
    pub tab_active: Rgb,
    pub tab_inactive: Rgb,
    pub tab_text: Rgb,
    pub status_bg: Rgb,
    pub status_text: Rgb,
}

/// Theme ids as stored in the session file (`ThemeType`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ThemeId(pub usize);

impl ThemeId {
    pub const LIGHT: ThemeId = ThemeId(0);
    pub const DARK: ThemeId = ThemeId(1);
    pub const TOKYO_NIGHT: ThemeId = ThemeId(2);

    pub fn count() -> usize {
        THEME_TABLE.len()
    }

    pub fn all() -> impl Iterator<Item = ThemeId> {
        (0..THEME_TABLE.len()).map(ThemeId)
    }

    /// Out-of-range ids fall back to the default (Tokyo Night), like `SetTheme`.
    pub fn from_index(i: i64) -> ThemeId {
        if i >= 0 && (i as usize) < THEME_TABLE.len() {
            ThemeId(i as usize)
        } else {
            ThemeId::TOKYO_NIGHT
        }
    }

    pub fn name(self) -> &'static str {
        THEME_TABLE[self.0].0
    }

    pub fn colors(self) -> &'static ThemeColors {
        &THEME_TABLE[self.0].1
    }

    /// Whether the editor background is dark (used to pick the base UI style).
    pub fn is_dark(self) -> bool {
        let Rgb(r, g, b) = self.colors().background;
        (r as u32 * 299 + g as u32 * 587 + b as u32 * 114) / 1000 < 128
    }
}

impl Default for ThemeId {
    fn default() -> Self {
        ThemeId::TOKYO_NIGHT
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn has_all_original_themes() {
        let names: Vec<_> = ThemeId::all().map(|t| t.name()).collect();
        assert_eq!(
            names,
            [
                "Light",
                "Dark",
                "Tokyo Night",
                "Tokyo Night Storm",
                "Tokyo Night Light",
                "Monokai",
                "Dracula",
                "One Dark",
                "Nord",
                "Gruvbox Dark",
                "Everforest Dark",
                "Everforest Light"
            ]
        );
        assert_eq!(ThemeId::LIGHT.colors().background, Rgb(255, 255, 255));
        assert!(!ThemeId::LIGHT.is_dark());
        assert!(ThemeId::TOKYO_NIGHT.is_dark());
        assert_eq!(ThemeId::from_index(-1), ThemeId::TOKYO_NIGHT);
        assert_eq!(ThemeId::from_index(99), ThemeId::TOKYO_NIGHT);
    }
}
