//! Native design tokens mirrored from docs/design/v0.2.0/prototype.css.
//! Widths are logical pixels at 100% application zoom, not physical pixels.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    pub surface: u32,
    pub sidebar: u32,
    pub paper: u32,
    pub cover: u32,
    pub cover_text: u32,
    pub text: u32,
    pub secondary: u32,
    pub divider: u32,
    pub edge: u32,
    pub accent: u32,
    pub primary: u32,
    pub selected: u32,
    pub hover: u32,
    pub ring: u32,
    pub highlight: u32,
    pub error: u32,
    pub error_surface: u32,
    pub primary_hover: u32,
}
pub const LIGHT: Palette = Palette {
    cover: 0x00de_eee8,
    cover_text: 0x0015_4d43,
    surface: 0x00ff_ffff,
    sidebar: 0x00f4_f6f6,
    paper: 0x00fb_fcfb,
    text: 0x001d_2b29,
    secondary: 0x0054_6560,
    divider: 0x00df_e5e3,
    edge: 0x0077_8983,
    accent: 0x0010_6451,
    primary: 0x0012_6452,
    selected: 0x00e1_f0eb,
    hover: 0x00eb_efee,
    ring: 0x0016_5dcc,
    highlight: 0x00fd_f0c6,
    error: 0x00a8_2b21,
    error_surface: 0x00ff_f1ed,
    primary_hover: 0x0009_4b3d,
};
pub const DARK: Palette = Palette {
    cover: 0x0023_443c,
    cover_text: 0x0093_e4c6,
    surface: 0x001a_2222,
    sidebar: 0x0013_1c1b,
    paper: 0x0017_201e,
    text: 0x00f0_f6f4,
    secondary: 0x00b6_c5c3,
    divider: 0x0035_4643,
    edge: 0x0087_9b96,
    accent: 0x0093_e4c6,
    primary: 0x0012_6452,
    selected: 0x0023_443c,
    hover: 0x002c_3836,
    ring: 0x00a7_c5ff,
    highlight: 0x0055_4622,
    error: 0x00ff_b5a9,
    error_surface: 0x0044_2a26,
    primary_hover: 0x0009_4b3d,
};
pub const CONTRAST: Palette = Palette {
    cover: 0x00c9_f2e3,
    cover_text: 0x0000_3427,
    text: 0x0000_0000,
    secondary: 0x0015_1515,
    divider: 0x0033_3333,
    edge: 0x0000_0000,
    accent: 0x0000_3427,
    primary: 0x0000_3427,
    selected: 0x00c9_f2e3,
    hover: 0x00e1_e8eb,
    ring: 0x0000_20ba,
    highlight: 0x00ff_ed70,
    primary_hover: 0x0006_2d23,
    ..LIGHT
};
/// The design has a light high-contrast reference. A separately selected dark
/// application appearance retains dark contrast instead of flashing white.
pub const DARK_CONTRAST: Palette = Palette {
    cover: 0x0015_382e,
    cover_text: 0x0093_e4c6,
    surface: 0x0000_0000,
    sidebar: 0x0010_1010,
    paper: 0x0000_0000,
    text: 0x00ff_ffff,
    secondary: 0x00ff_ffff,
    divider: 0x00ff_ffff,
    edge: 0x00ff_ffff,
    accent: 0x0093_e4c6,
    primary: 0x0000_3427,
    selected: 0x0015_382e,
    hover: 0x0022_2222,
    ring: 0x00a7_c5ff,
    highlight: 0x0055_4622,
    error: 0x00ff_b5a9,
    error_surface: 0x0044_2a26,
    primary_hover: 0x0016_4c3e,
};
pub const fn palette(dark: bool, contrast: bool) -> Palette {
    match (dark, contrast) {
        (false, false) => LIGHT,
        (true, false) => DARK,
        (false, true) => CONTRAST,
        (true, true) => DARK_CONTRAST,
    }
}

#[derive(Clone, Copy, Debug)]
// These responsive breakpoints are orthogonal derived predicates, not
// mutually exclusive application states.
#[allow(clippy::struct_excessive_bools)]
pub struct Layout {
    scale: f32,
    pub rail_width: f32,
    pub rail_docked: bool,
    pub reader_docked: bool,
    pub reader_width: f32,
    pub settings_compact: bool,
    pub settings_scroll_page: bool,
    pub field_stacked: bool,
    pub settings_width: f32,
    pub settings_inset: f32,
    pub conversation_column: f32,
}
impl Layout {
    pub fn new(width: f32, height: f32, zoom_percent: u16) -> Self {
        let scale = f32::from(zoom_percent) / 100.;
        let rail_width = 260. * scale;
        let rail_docked = width >= 864. * scale;
        let reader_docked = width > 1088. * scale;
        let reader_width = (width * 0.26).clamp(336. * scale, 416. * scale);
        let settings_compact = width <= 960. * scale || height <= 544. * scale;
        let settings_inset = if width <= 672. * scale {
            16.
        } else if settings_compact {
            24.
        } else {
            40.
        } * scale;
        Self {
            scale,
            rail_width,
            rail_docked,
            reader_docked,
            reader_width,
            settings_compact,
            settings_scroll_page: height <= 528. * scale,
            field_stacked: width <= 672. * scale,
            settings_width: 992. * scale,
            settings_inset,
            conversation_column: 696. * scale,
        }
    }
    pub fn px(self, value: f32) -> f32 {
        value * self.scale
    }
    // Dock only when the text column can keep its full width throughout the transition.
    pub fn can_dock_reader(self, viewport: f32) -> bool {
        self.reader_docked && self.conversation_width(viewport, true) >= self.conversation_column
    }

    pub fn conversation_width(self, viewport: f32, reader_visible: bool) -> f32 {
        let free = viewport
            - if self.rail_docked {
                self.rail_width
            } else {
                0.
            }
            - if self.reader_docked && reader_visible {
                self.reader_width
            } else {
                0.
            };
        let gutter = if viewport <= self.px(672.) {
            self.px(35.2)
        } else {
            self.px(64.)
        };
        self.conversation_column.min((free - gutter).max(0.))
    }
}
// Unbranded, original prototype glyphs. Inline data makes the same drawing
// available on all native platforms without relying on the default icon bundle.
#[cfg(feature = "gpui-ui")]
/// Decorative only. The adjacent text provides the accessible product name.
pub fn answer_mark() -> gpui_kit::Img {
    use std::sync::{Arc, LazyLock};
    static MARK: LazyLock<Arc<gpui_kit::Image>> = LazyLock::new(|| {
        Arc::new(gpui_kit::Image::from_bytes(
            gpui_kit::ImageFormat::Svg,
            include_bytes!("../../../assets/brand/app-icon.svg").to_vec(),
        ))
    });
    gpui_kit::img(Arc::clone(&MARK))
}

#[cfg(feature = "gpui-ui")]
/// Compact wordmark from the approved v0.2.0 prototype; local bytes only.
pub fn brand_logo(dark: bool) -> gpui_kit::Img {
    use std::sync::{Arc, LazyLock};
    static LIGHT: LazyLock<Arc<gpui_kit::Image>> = LazyLock::new(|| {
        Arc::new(gpui_kit::Image::from_bytes(
            gpui_kit::ImageFormat::Svg,
            include_bytes!("../../../assets/brand/logo-compact.svg").to_vec(),
        ))
    });
    static DARK: LazyLock<Arc<gpui_kit::Image>> = LazyLock::new(|| {
        Arc::new(gpui_kit::Image::from_bytes(
            gpui_kit::ImageFormat::Svg,
            include_bytes!("../../../assets/brand/logo-compact-reverse.svg").to_vec(),
        ))
    });
    gpui_kit::img(if dark {
        Arc::clone(&DARK)
    } else {
        Arc::clone(&LIGHT)
    })
}

#[cfg(feature = "gpui-ui")]
fn icon_path(name: &str) -> &'static str {
    match name {
        "back" => "M20 12H4m7-7-7 7 7 7",
        "panel" => "M3 4h18v16H3zM9 4v16",
        "plus" => "M12 5v14M5 12h14",
        "search" => "M17 10a7 7 0 1 1-14 0 7 7 0 0 1 14 0m-2 5 6 6",
        "chat" => "M20 14a4 4 0 0 1-4 4H9l-5 3V7a4 4 0 0 1 4-4h8a4 4 0 0 1 4 4z",
        "gear" => {
            "M9 4 10 2h4l1 2 2 1 2.5-.2 2 3.5L20 11v2l1.5 2.7-2 3.5L17 19l-2 1-1 2h-4l-1-2-2-1-2.5.2-2-3.5L4 13v-2L2.5 8.3l2-3.5L7 5zM16 12a4 4 0 1 1-8 0 4 4 0 0 1 8 0"
        }
        "book" => "M12 6Q7 3 2 5v14q5-2 10 1 5-3 10-1V5q-5-2-10 1v14",
        "database" => {
            "M3 6a9 3.5 0 1 0 18 0 9 3.5 0 1 0-18 0v12c0 5 18 5 18 0V6M3 12c0 5 18 5 18 0"
        }
        "up" => "M12 20V4M5 11l7-7 7 7",
        "left" => "m15 6-6 6 6 6",
        "right" => "m9 6 6 6-6 6",
        "close" => "M6 6l12 12M18 6 6 18",
        "copy" => "M9 9h12v12H9zM5 15H3V3h12v2",
        "note" => "M12 4H4v16h16v-8M10 11l9-9 3 3-9 9-4 1z",
        "undo" => "M3 4v6h6M3 10a9 9 0 1 1 1.5 8",
        "shield" => "M12 2 3 6v6q1 7 9 10 8-3 9-10V6zM8 12l3 3 5-6",
        "tune" => {
            "M3 7h8M17 7h4M3 17h3M12 17h9M17 7a3 3 0 1 1-6 0 3 3 0 1 1 6 0M12 17a3 3 0 1 1-6 0 3 3 0 1 1 6 0"
        }
        "access" => "M14 4a2 2 0 1 0-4 0 2 2 0 1 0 4 0M3 8q9 3 18 0M12 10v4l-5 8M12 14l5 8",
        "file" => "M5 2h10l4 4v16H5zM14 2v5h5M9 12h6M9 16h6",
        "layers" => "M2 7l10-5 10 5-10 5zM2 12l10 5 10-5M2 17l10 5 10-5",
        "info" => "M22 12a10 10 0 1 0-20 0 10 10 0 1 0 20 0M12 11v6M12 7v.4",
        "link" => {
            "M10 14a5 5 0 0 0 7 0l3-3a5 5 0 0 0-7-7l-2 2m3 4a5 5 0 0 0-7 0l-3 3a5 5 0 0 0 7 7l2-2"
        }
        _ => "",
    }
}

#[cfg(feature = "gpui-ui")]
pub fn icon(name: &str) -> gpui_kit::component::Icon {
    let path = icon_path(name);
    gpui_kit::component::Icon::default().data(format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round"><path d="{path}"/></svg>"#
    ).as_bytes())
}

/// Leading icon for an active settings category. The extra nine logical pixels
/// paint the folio's inset 3 × 17.6 px rounded indicator; the existing 19 px
/// pictogram stays in the same position and the marker adds no accessibility node.
#[cfg(feature = "gpui-ui")]
pub fn settings_category_icon(
    name: &str,
    layout: Layout,
    active: bool,
) -> gpui_kit::component::Icon {
    use gpui_kit::{Styled as _, px};
    if !active {
        return icon(name).size(px(layout.px(19.)));
    }
    let path = icon_path(name);
    gpui_kit::component::Icon::default()
        .data(format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 28 19"><rect x="0" y="1.4" width="3" height="17.6" rx="1.5" fill="currentColor"/><g transform="translate(9 0) scale(.7916666667)" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round"><path d="{path}"/></g></svg>"#
        ).as_bytes())
        .w(px(layout.px(28.)))
        .h(px(layout.px(19.)))
}

/// Native disclosure marker matching the solid triangle in the folio summary.
#[cfg(feature = "gpui-ui")]
pub fn disclosure_marker(expanded: bool) -> gpui_kit::component::Icon {
    let path = if expanded {
        "M0 .5H9L4.5 8.5Z"
    } else {
        "M0 0L8 4.5L0 9Z"
    };
    gpui_kit::component::Icon::default().data(format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 9 9"><path fill="currentColor" d="{path}"/></svg>"#
    ).as_bytes())
}

#[cfg(feature = "gpui-ui")]
pub fn reader_illustration() -> gpui_kit::component::Icon {
    gpui_kit::component::Icon::default().data(br###"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 160 160" preserveAspectRatio="xMaxYMax meet" >
       <defs>
        <pattern id="hatch" width="3" height="3" patternUnits="userSpaceOnUse"><path d="M0 3 3 0" stroke="currentColor" stroke-width=".6"/></pattern>
        <g id="pillar" stroke="currentColor" fill="none" stroke-width=".9">
          <path d="M-2 0H17V4H-2ZM0 5H15V8H0ZM2 9H13L14 66H1ZM0 67H15V70H0ZM-2 71H17V74H-2Z"/>
          <path d="M4 10 3 65M6 10 5.8 65M8 10V65M10 10 11 65M12 10 13 65M-1 2H16"/>
        </g>
       </defs>
       <g transform="translate(19 25) rotate(-5 75 80)" fill="none" stroke="currentColor" stroke-width="1">
        <path d="M0 42 83 0 166 42V45H0ZM10 41 83 5 156 41Z"/>
        <path d="M20 39 83 9 146 39Z" fill="url(#hatch)"/>
        <path d="M4 46H162V50H4ZM7 51H159V59H7ZM8 55H158" stroke-dasharray="2 1"/>
        <path d="M7 60H159M6 62H160M9 64H157M7 139H160V143H7ZM3 144H164V148H3ZM-1 149H168V153H-1ZM-6 154H172V159H-6Z"/>
        <use href="#pillar" x="12" y="64"/><use href="#pillar" x="37" y="64"/><use href="#pillar" x="62" y="64"/><use href="#pillar" x="87" y="64"/><use href="#pillar" x="112" y="64"/><use href="#pillar" x="137" y="64"/>
        <path fill="url(#hatch)" d="M29 71h6v58h-6zm25 0h6v58h-6zm25 0h6v58h-6zm25 0h6v58h-6zm25 0h6v58h-6z"/>
       </g>
      </svg>"###)
}

#[cfg(feature = "gpui-ui")]
pub fn apply_theme(theme: &mut gpui_kit::component::Theme, p: Palette, zoom: u16) {
    let h = |v| gpui_kit::rgb(v).into();
    let scale = f32::from(zoom) / 100.;
    theme.font_size = gpui_kit::px(16. * scale);
    theme.mono_font_size = gpui_kit::px(13. * scale);
    theme.radius = gpui_kit::px(8. * scale);
    theme.radius_lg = gpui_kit::px(12. * scale);
    let c = &mut theme.colors;
    c.background = h(p.surface);
    // Native dialog backdrops share the folio overlay, including its alpha.
    c.overlay = gpui_kit::rgba(0x0b1d_224f).into();
    c.foreground = h(p.text);
    c.border = h(p.divider);
    c.input = h(p.edge);
    c.ring = h(p.ring);
    c.caret = h(p.text);
    c.muted = h(p.sidebar);
    c.muted_foreground = h(p.secondary);
    c.accent = h(p.selected);
    c.accent_foreground = h(p.accent);
    c.primary = h(p.primary);
    c.primary_foreground = h(0x00ff_ffff);
    c.primary_hover = h(p.primary_hover);
    c.primary_active = h(p.primary_hover);
    c.link = h(p.accent);
    c.link_hover = h(p.accent);
    c.link_active = h(p.accent);
    c.sidebar = h(p.sidebar);
    c.sidebar_foreground = h(p.text);
    c.sidebar_border = h(p.divider);
    c.sidebar_accent = h(p.selected);
    c.sidebar_accent_foreground = h(p.accent);
    c.sidebar_primary = h(p.primary);
    c.sidebar_primary_foreground = h(0x00ff_ffff);
    c.button = h(p.surface);
    c.button_foreground = h(p.text);
    c.button_hover = h(p.hover);
    c.button_active = h(p.selected);
    c.button_primary = h(p.primary);
    c.button_primary_foreground = h(0x00ff_ffff);
    c.button_primary_hover = h(p.primary_hover);
    c.button_primary_active = h(p.primary_hover);
    c.secondary = h(p.sidebar);
    c.secondary_foreground = h(p.text);
    c.secondary_hover = h(p.hover);
    c.secondary_active = h(p.selected);
    c.button_secondary = h(p.sidebar);
    c.button_secondary_foreground = h(p.text);
    c.button_secondary_hover = h(p.hover);
    c.button_secondary_active = h(p.selected);
    c.list = h(p.surface);
    c.list_active = h(p.selected);
    c.list_active_border = h(p.accent);
    c.list_hover = h(p.hover);
    c.list_head = h(p.sidebar);
    c.list_highlight_foreground = h(p.accent);
    c.popover = h(p.surface);
    c.popover_foreground = h(p.text);
    c.selection = h(p.selected);
    c.slider_bar = h(p.primary);
    c.slider_thumb = h(p.primary);
    c.switch = h(p.edge);
    c.switch_thumb = h(p.surface);
    c.danger = h(p.error);
    c.danger_foreground = h(if theme.mode.is_dark() {
        0x001d_2b29
    } else {
        0x00ff_ffff
    });
    c.success = h(p.accent);
    c.success_foreground = h(p.surface);
    c.title_bar = h(p.surface);
    c.title_bar_border = h(p.divider);
    c.status_bar = h(p.surface);
    c.status_bar_border = h(p.divider);
}
#[cfg(test)]
mod tests {
    use super::*;
    fn near(a: f32, b: f32) {
        assert!((a - b).abs() < 0.01, "{a} != {b}");
    }
    #[test]
    fn reference_palette_matches_prototype_semantics() {
        assert_eq!(palette(false, false), LIGHT);
        assert_eq!(LIGHT.primary, 0x0012_6452);
        assert_eq!(LIGHT.sidebar, 0x00f4_f6f6);
        assert_eq!(LIGHT.selected, 0x00e1_f0eb);
        assert_eq!(DARK.surface, 0x001a_2222);
        assert_eq!(palette(false, true), CONTRAST);
        assert_eq!(CONTRAST.selected, 0x00c9_f2e3);
        assert_eq!(CONTRAST.ring, 0x0000_20ba);
        assert_eq!(palette(true, true), DARK_CONTRAST);
    }
    #[test]
    fn reference_dimensions_and_reflow_thresholds() {
        let wide = Layout::new(1440., 920., 100);
        near(wide.rail_width, 260.);
        near(wide.reader_width, 374.4);
        assert!(wide.can_dock_reader(1440.));
        assert!(!Layout::new(1200., 920., 100).can_dock_reader(1200.));
        assert!(!Layout::new(1440., 920., 125).can_dock_reader(1440.));
        let mut collapsed = Layout::new(1200., 920., 100);
        collapsed.rail_docked = false;
        assert!(collapsed.can_dock_reader(1200.));
        near(wide.conversation_width(1440., true), 696.);
        near(wide.settings_width, 992.);
        near(wide.settings_inset, 40.);
        assert!(
            wide.rail_docked
                && wide.reader_docked
                && !wide.settings_compact
                && !wide.settings_scroll_page
        );
        assert!(Layout::new(1440., 920., 200).settings_scroll_page);
        assert!(Layout::new(672., 860., 100).field_stacked);
        assert!(!Layout::new(673., 860., 100).field_stacked);
        assert!(Layout::new(1344., 920., 200).field_stacked);
        let compact = Layout::new(780., 860., 100);
        assert!(!compact.rail_docked && !compact.reader_docked && compact.settings_compact);
        near(compact.conversation_width(780., false), 696.);
        let zoom = Layout::new(1440., 920., 200);
        assert!(zoom.settings_compact);
        near(zoom.settings_inset, 48.);
        near(zoom.px(48.), 96.);
    }
}
