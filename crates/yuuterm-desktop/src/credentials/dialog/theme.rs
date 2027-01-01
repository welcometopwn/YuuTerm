use std::{
    collections::BTreeMap,
    sync::{LazyLock, Mutex},
};
use yuuterm_core::config::Preferences;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Palette {
    pub chrome: u32,
    pub text: u32,
    pub muted: u32,
    pub field: u32,
    pub accent: u32,
    pub control_line: u32,
    pub primary: u32,
    pub primary_line: u32,
}

static PALETTES: LazyLock<BTreeMap<String, Palette>> = LazyLock::new(|| {
    let source = include_str!("../../../../../ui/chrome-colors.json");
    let themes: BTreeMap<String, BTreeMap<String, String>> =
        serde_json::from_str(source).expect("bundled chrome colors");
    themes
        .into_iter()
        .map(|(name, ui)| {
            let color = |key: &str| {
                let rgb = u32::from_str_radix(&ui[key][1..], 16).expect("bundled #rrggbb");
                // Win32 COLORREF stores red in the low byte.
                rgb.swap_bytes() >> 8
            };
            (
                name,
                Palette {
                    chrome: color("chrome"),
                    text: color("text"),
                    muted: color("muted"),
                    field: color("field"),
                    accent: color("accent"),
                    control_line: color("controlLine"),
                    primary: color("primary"),
                    primary_line: color("primaryLine"),
                },
            )
        })
        .collect()
});

// Same fallback as themeFor in ui/themes.ts for legacy and unknown IDs.
fn resolve(id: &str, mocha: bool) -> Palette {
    PALETTES
        .get(id)
        .copied()
        .unwrap_or_else(|| PALETTES[if mocha { "catppuccin-mocha" } else { "neutral" }])
}

// Snapshot once per modal. Never lock the configuration in a Win32 callback.
static ACTIVE: LazyLock<Mutex<Palette>> = LazyLock::new(|| Mutex::new(resolve("", false)));

pub(crate) fn apply_theme(prefs: &Preferences) {
    let palette = resolve(&prefs.theme, prefs.mocha);
    *ACTIVE.lock().unwrap_or_else(|e| e.into_inner()) = palette;
}

pub(super) fn current() -> Palette {
    *ACTIVE.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_colors_match_theme_selection_and_legacy_defaults() {
        assert_eq!(resolve("nord", true).chrome, 0x52423b);
        assert_eq!(resolve("nord", false).accent, 0xd0c088);
        assert_eq!(resolve("", true), resolve("catppuccin-mocha", false));
        assert_eq!(resolve("removed", false), resolve("neutral", true));
        for (id, palette) in PALETTES.iter() {
            assert_eq!(resolve(id, false), *palette);
            assert_ne!(palette.field, palette.text);
        }
    }
}
