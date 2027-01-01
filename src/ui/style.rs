use super::{
    icons,
    state::{Dashboard, Intent},
};
use rune::{Color, El, Icon, TextStyle, Tx, col, el, icon, row, text};

#[derive(Clone, Copy)]
pub(super) struct Style {
    pub compact: bool,
    pub large: bool,
    pub width: f32,
    pub paper: Color,
    pub side: Color,
    pub raised: Color,
    pub low: Color,
    pub hover: Color,
    pub ink: Color,
    pub soft: Color,
    pub line: Color,
    pub stroke: Color,
    pub accent: Color,
    pub fill: Color,
    pub tint: Color,
    pub hero: Color,
    pub glow: Color,
    pub wave: Color,
    pub green: Color,
    pub mint: Color,
    pub amber: Color,
    pub honey: Color,
    /// Fill behind the active tab, always lifted above `low`.
    pub tab: Color,
    /// Track of a switch that is off. It must never outshine one that is on.
    pub off: Color,
}

#[derive(Clone, Copy)]
pub(super) enum Tone {
    Accent,
    Green,
    Amber,
}

#[derive(Clone, Copy)]
pub(super) enum Kind {
    Primary,
    Secondary,
    Link,
    Selected,
}

impl Style {
    pub fn new(dark: bool, w: f32, large: bool, contrast: bool) -> Self {
        let c = |light, night| Color::srgb(if dark { night } else { light });
        let compact = w < 900.;
        let mut style = Self {
            large,
            compact,
            width: if compact {
                w - 44.
            } else {
                (w - 282.).min(910.)
            },
            paper: c(0xffffff, 0x15171e),
            side: c(0xf6f7fb, 0x1b1e27),
            raised: c(0xffffff, 0x1c202b),
            low: c(0xf5f6fa, 0x232733),
            hover: c(0xeef0f6, 0x2a2f3a),
            ink: c(0x191e31, 0xf2f4fc),
            soft: c(0x555f75, 0xb1bad0),
            line: c(0xe3e6f0, 0x313541),
            stroke: c(0xd4d9e6, 0x424858),
            accent: c(0x414fd0, 0xa5afff),
            fill: c(0x4856df, 0x505dd6),
            tint: c(0xebedff, 0x2a3053),
            hero: c(0xf2f3ff, 0x21253d),
            glow: c(0xd2d8ff, 0x343d74),
            wave: c(0x697aff, 0x9faaff),
            green: c(0x00745c, 0x66e5c0),
            mint: c(0xdcf7ed, 0x123e39),
            amber: c(0x925110, 0xfac270),
            honey: c(0xfff4dd, 0x372d21),
            tab: c(0xffffff, 0x353b52),
            off: c(0x7c859a, 0x6b748c),
        };
        if contrast {
            style.paper = c(0xffffff, 0x04060e);
            style.ink = c(0x000000, 0xffffff);
            style.soft = c(0x232739, 0xf2f4ff);
            style.line = c(0x636a80, 0x939ab1);
            style.stroke = style.line;
            style.fill = c(0x2433a6, 0x3544c5);
            style.accent = c(0x162593, 0xd0d7ff);
            style.green = c(0x004738, 0xabffe2);
            style.amber = c(0x6f3500, 0xffdda7);
            style.off = c(0x4a5268, 0x7f89a1);
        }
        style
    }

    pub fn colors(self, tone: Tone) -> (Color, Color) {
        match tone {
            Tone::Accent => (self.accent, self.tint),
            Tone::Amber => (self.amber, self.honey),
            Tone::Green => (self.green, self.mint),
        }
    }

    pub fn button(
        self,
        id: &str,
        label: &str,
        shape: Option<&'static Icon>,
        kind: Kind,
        action: Intent,
    ) -> El {
        let (color, bg, border, hover) = match kind {
            Kind::Primary => (Color::WHITE, self.fill, self.fill, Color::srgb(0x3946bb)),
            Kind::Secondary => (self.ink, self.raised, self.stroke, self.hover),
            Kind::Link => (
                self.accent,
                Color::TRANSPARENT,
                Color::TRANSPARENT,
                self.tint,
            ),
            Kind::Selected => (self.accent, self.tint, self.accent, self.tint),
        };
        let mut item = control(row(), id, label, action)
            .center()
            .gap(8.)
            .h(if self.large { 44. } else { 38. })
            .px(if matches!(kind, Kind::Link) { 6. } else { 14. })
            .radius(10.)
            .fill(bg)
            .border(1., border)
            .hover(hover)
            .press(self.wave.alpha(0.28));
        if matches!(kind, Kind::Primary) {
            item = item.shadow(2., 5., self.fill.alpha(0.16));
        }
        let text = label_text(label, 13., color).a11y_hidden();
        let Some(shape) = shape else {
            return item.child(text);
        };
        let tint = if matches!(kind, Kind::Secondary) {
            self.accent
        } else {
            color
        };
        let mark = glyph(shape, 16., tint);
        // A chevron points at where the action leads, so it follows the text.
        if std::ptr::eq(shape, &icons::NEXT) {
            item.child(text).child(mark)
        } else {
            item.child(mark).child(text)
        }
    }

    pub fn badge(self, name: &str, tone: Tone) -> El {
        let (ink, bg) = self.colors(tone);
        row()
            .self_start()
            .center_y()
            .h(26.)
            .px(10.)
            .gap(6.)
            .radius(14.)
            .fill(bg)
            .child(el().size(7., 7.).radius(4.).fill(ink))
            .child(label_text(name, 12., ink))
    }

    pub fn help(self, message: &str) -> El {
        row()
            .w_full()
            .padding(13.)
            .radius(12.)
            .fill(self.low)
            .gap(10.)
            .child(glyph(&icons::INFO, 16., self.soft).mt(2.))
            .child(copy(message, 13., self.soft).grow(1.).wrap())
    }

    pub fn card(self) -> El {
        col().radius(14.).fill(self.raised).border(1., self.line)
    }

    pub fn tile(self, shape: &'static Icon, tone: Tone, size: f32) -> El {
        let (ink, bg) = self.colors(tone);
        el().size(size, size)
            .center()
            .radius(size * 0.3)
            .fill(bg)
            .child(glyph(shape, size * 0.51, ink))
    }

    pub fn heading(self, label: &str) -> El {
        label_text(label, 16., self.ink).role("heading")
    }

    pub fn title(self, label: &str, action: El) -> El {
        row()
            .w_full()
            .center_y()
            .justify_between()
            .h(if self.large { 46. } else { 40. })
            .child(label_text(label, 24., self.ink).role("heading"))
            .child(action)
    }

    pub fn toggle(self, id: &str, name: &str, on: bool, action: Intent) -> El {
        control(row(), id, name, action)
            .role("switch")
            .checked(on)
            .center_y()
            .gap(10.)
            .h(if self.large { 44. } else { 34. })
            .px(3.)
            .radius(6.)
            .child(copy(name, 13., self.soft).a11y_hidden())
            .child(self.knob(on))
    }

    pub fn knob(self, on: bool) -> El {
        let (width, height) = if self.large { (47., 28.) } else { (39., 22.) };
        el().size(width, height)
            .radius(height / 2.)
            .fill(if on { self.fill } else { self.off })
            .a11y_hidden()
            .child(
                el().size(height - 6., height - 6.)
                    .absolute(if on { width - height + 3. } else { 3. }, 3.)
                    .radius(height / 2.)
                    .fill(Color::WHITE)
                    .shadow(1., 2., Color::BLACK.alpha(0.14)),
            )
    }
}

pub(super) fn glyph(shape: &'static Icon, size: f32, color: Color) -> El {
    icon(shape, size).color(color).a11y_hidden()
}

/// A control that cannot act must also look inactive.
pub(super) fn enabled(element: El, enabled: bool) -> El {
    element
        .disabled(!enabled)
        .opacity(if enabled { 1. } else { 0.55 })
}

pub(super) fn control(element: El, id: &str, label: &str, action: Intent) -> El {
    element
        .key(id.to_owned())
        .role("button")
        .label(label.to_owned())
        .focusable(true)
        .press_on_return()
        .on_press(move |s: &mut Dashboard, tx: &mut Tx| s.act(action, tx))
}

pub(super) fn label_text(label: &str, size: f32, color: Color) -> El {
    text(label.to_owned())
        .font(TextStyle::new(size, 650.).lh((size * 1.32).ceil()))
        .color(color)
}

pub(super) fn copy(label: &str, size: f32, color: Color) -> El {
    text(label.to_owned())
        .font(TextStyle::new(size, 420.).lh((size * 1.45).ceil()))
        .color(color)
}

pub(super) fn dbm(level: i16) -> String {
    format!("{level} dBm").replace('-', "−")
}

pub(super) fn elapsed(at: std::time::Duration) -> String {
    let s = at.as_secs();
    format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}
