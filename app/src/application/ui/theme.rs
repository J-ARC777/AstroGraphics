//! Color tokens, fonts and small shared widgets from the design brief.
use egui::epaint::text::{FontTweak, VariationCoords};
use egui::{
    Button, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Painter, Pos2, Rect, Response,
    RichText, Sense, Shape, Stroke, StrokeKind, TextStyle, Ui, Vec2, pos2, vec2,
};

pub const fn hex(c: u32) -> Color32 {
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}
pub const BG: Color32 = hex(0x040506);
pub const PANEL: Color32 = hex(0x08090b);
pub const RAISED: Color32 = hex(0x0f1114);
pub const CHIP: Color32 = hex(0x1a1d22);
pub const BORDER: Color32 = hex(0x383e47);
pub const BORDER_STRONG: Color32 = hex(0x58606b);
pub const TEXT: Color32 = hex(0xf1f1f1);
pub const QUIET: Color32 = hex(0xa6a6a6);
pub const WIRE: Color32 = hex(0x8c8c8c);
pub const SURROUND: Color32 = hex(0x020202);
pub const BUFFER: Color32 = hex(0xe8893a);
pub const BUFFER_FILL: Color32 = hex(0x3a2513);
/// Subgraphs: redder than the lavender of analysis and data nodes.
pub const SUBGRAPH: Color32 = hex(0xc070c8);
pub const SUBGRAPH_FILL: Color32 = hex(0x2a1430);
pub const ANALYSIS: Color32 = hex(0xa99bff);
/// Nodes that make masks, and the sockets and wires of masks.
pub const MASK: Color32 = hex(0xffffff);
/// Wires and sockets: not known yet, one channel, and red, green and blue.
pub const UNKNOWN: Color32 = hex(0x666666);
pub const MONO: Color32 = hex(0x9ba1a9);
pub const RGB: Color32 = hex(0x86a9de);
pub const FOCUS: Color32 = hex(0x5aa9ff);
/// Red, green and blue in plots.
pub const CHANNELS: [Color32; 3] = [hex(0xd06a5e), hex(0x6fae6a), hex(0x6c93d8)];
pub const WARN: Color32 = hex(0xf5c842);
pub const ERROR: Color32 = hex(0xff6b5e);

pub fn regular(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}
pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}

/// The font of the app, in some weight.
pub fn roboto(weight: f32) -> FontData {
    FontData::from_static(include_bytes!("../../../assets/RobotoMono.ttf"))
        .tweak(FontTweak { coords: VariationCoords::new([(b"wght", weight)]), ..Default::default() })
}

pub fn apply(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::empty();
    for (name, weight) in [("regular", 400.0), ("semibold", 600.0)] {
        fonts.font_data.insert(name.into(), roboto(weight).into());
    }
    let mut chains = [vec!["regular".to_owned()], vec!["semibold".to_owned()]];
    // Roboto Mono has no arrows. Borrow them from the Windows monospace font when it is there.
    if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\consola.ttf") {
        fonts.font_data.insert("fallback".into(), FontData::from_owned(bytes).into());
        chains.iter_mut().for_each(|c| c.push("fallback".into()));
    }
    let [regular_chain, semibold_chain] = chains;
    for family in [FontFamily::Monospace, FontFamily::Proportional] {
        fonts.families.insert(family, regular_chain.clone());
    }
    fonts.families.insert(FontFamily::Name("semibold".into()), semibold_chain);
    ctx.set_fonts(fonts);
    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|s| {
        for (style, size) in [
            (TextStyle::Small, 13.0),
            (TextStyle::Body, 14.0),
            (TextStyle::Button, 14.0),
            (TextStyle::Monospace, 14.0),
            (TextStyle::Heading, 17.0),
        ] {
            s.text_styles.insert(style, regular(size));
        }
        s.spacing.button_padding = vec2(8.0, 2.0);
        s.spacing.interact_size.y = 24.0;
        s.spacing.item_spacing = vec2(6.0, 5.0);
        s.animation_time = 0.0;
        let v = &mut s.visuals;
        v.panel_fill = PANEL;
        v.window_fill = RAISED;
        v.extreme_bg_color = BG;
        v.window_stroke = Stroke::new(1.0, TEXT);
        v.window_corner_radius = CornerRadius::ZERO;
        v.menu_corner_radius = CornerRadius::ZERO;
        v.window_shadow = egui::Shadow::NONE;
        v.popup_shadow = egui::Shadow::NONE;
        v.selection.bg_fill = TEXT;
        v.selection.stroke = Stroke::new(1.0, BG);
        v.slider_trailing_fill = true;
        let w = &mut v.widgets;
        for (state, fill, border, text) in [
            (&mut w.noninteractive, PANEL, BORDER, TEXT),
            (&mut w.inactive, RAISED, BORDER_STRONG, TEXT),
            (&mut w.hovered, CHIP, TEXT, TEXT),
            (&mut w.active, CHIP, TEXT, TEXT),
            (&mut w.open, CHIP, TEXT, TEXT),
        ] {
            state.bg_fill = fill;
            state.weak_bg_fill = fill;
            state.bg_stroke = Stroke::new(1.0, border);
            state.fg_stroke = Stroke::new(1.0, text);
            state.corner_radius = CornerRadius::same(3);
            state.expansion = 0.0;
        }
    });
}

#[derive(Clone, Copy, PartialEq)]
pub enum Glyph {
    Square,
    Merged,
    Diamond,
    HalfCircle,
    Open,
    Circle,
    Triangle,
}

/// Role and socket glyphs are drawn, because Roboto Mono does not contain them all.
pub fn glyph(p: &Painter, g: Glyph, c: Pos2, size: f32, color: Color32) {
    let r = size * 0.5;
    let rect = Rect::from_center_size(c, Vec2::splat(size));
    let line = Stroke::new((size * 0.11).max(1.0), color);
    match g {
        Glyph::Square => {
            p.rect_filled(rect, 0.0, color);
        }
        Glyph::Open => {
            p.rect_stroke(rect, 0.0, line, StrokeKind::Inside);
        }
        Glyph::Merged => {
            p.rect_stroke(rect, 0.0, line, StrokeKind::Inside);
            p.rect_filled(rect.shrink(size * 0.25), 0.0, color);
        }
        Glyph::Circle => {
            p.circle_filled(c, r, color);
        }
        Glyph::Diamond => {
            let r = r * 1.15;
            p.add(Shape::convex_polygon(
                vec![pos2(c.x, c.y - r), pos2(c.x + r, c.y), pos2(c.x, c.y + r), pos2(c.x - r, c.y)],
                color,
                Stroke::NONE,
            ));
        }
        Glyph::Triangle => {
            p.add(Shape::convex_polygon(
                vec![pos2(c.x, c.y - r), pos2(c.x + r, c.y + r), pos2(c.x - r, c.y + r)],
                color,
                Stroke::NONE,
            ));
        }
        Glyph::HalfCircle => {
            let arc = (0..=12)
                .map(|i| {
                    let a = std::f32::consts::PI * (0.5 + i as f32 / 12.0);
                    c + r * vec2(a.cos(), a.sin())
                })
                .collect();
            p.add(Shape::convex_polygon(arc, color, Stroke::NONE));
            p.circle_stroke(c, r - line.width * 0.5, line);
        }
    }
}

pub fn legend(ui: &mut Ui, g: Glyph, color: Color32, label: &str) {
    ui.spacing_mut().item_spacing.x = 5.0;
    let icon = |ui: &mut Ui| {
        let (r, _) = ui.allocate_exact_size(vec2(10.0, 14.0), Sense::hover());
        glyph(ui.painter(), g, r.center(), 9.0, color);
    };
    // Keep the glyph left of its label in right-to-left rows too.
    if ui.layout().prefer_right_to_left() {
        ui.label(quiet(label));
        icon(ui);
    } else {
        icon(ui);
        ui.label(quiet(label));
    }
    ui.add_space(9.0);
}

pub fn quiet(s: impl Into<String>) -> RichText {
    RichText::new(s).font(regular(13.0)).color(QUIET)
}
pub fn small(s: impl Into<String>) -> RichText {
    RichText::new(s).font(regular(13.0)).color(TEXT)
}

/// Button that turns to inverse video while on.
pub fn toggle(ui: &mut Ui, on: bool, label: &str) -> Response {
    let text = RichText::new(label);
    ui.add(if on { Button::new(text.color(BG)).fill(TEXT).stroke(Stroke::new(1.0, TEXT)) } else { Button::new(text) })
}

/// Small filled label, e.g. VIEW STRETCH.
pub fn badge(ui: &mut Ui, label: &str, fill: Color32) {
    let text = ui.painter().layout_no_wrap(label.into(), semibold(13.0), BG);
    let (r, _) = ui.allocate_exact_size(text.size() + vec2(12.0, 2.0), Sense::hover());
    ui.painter().rect_filled(r, 2.0, fill);
    ui.painter().galley(r.min + vec2(6.0, 1.0), text, BG);
}

/// Panel header: 13 px, letter-spaced, quiet, with a divider under it.
pub fn header<R>(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    let r = egui::Frame::NONE.fill(PANEL).inner_margin(egui::Margin::symmetric(10, 2)).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.set_min_width(ui.available_width());
            ui.label(small(title).extra_letter_spacing(1.0));
            add(ui)
        })
        .inner
    });
    let rect = r.response.rect;
    ui.painter().hline(rect.x_range(), rect.bottom(), Stroke::new(1.0, BORDER));
    r.inner
}

/// Fills the room that is there, and never asks for more: what is too long is cut off. In a panel, contents would
/// otherwise make it wider.
pub fn fixed<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let room = ui.available_rect_before_wrap();
    let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(room));
    inner.shrink_clip_rect(room);
    let out = add(&mut inner);
    ui.advance_cursor_after_rect(room);
    out
}

/// Text that is cut off where it would not leave this much room in its row.
pub fn cut(ui: &mut Ui, leave: f32, text: egui::RichText) -> egui::Response {
    ui.scope(|ui| {
        ui.set_max_width((ui.available_width() - leave).max(20.0));
        ui.add(egui::Label::new(text).truncate())
    })
    .inner
}

/// The channel that the viewer shows alone.
pub const RED: Color32 = Color32::from_rgb(0xff, 0x6b, 0x5e);
pub const GREEN: Color32 = Color32::from_rgb(0x6f, 0xd6, 0x6f);
pub const BLUE: Color32 = Color32::from_rgb(0x74, 0xa9, 0xff);
