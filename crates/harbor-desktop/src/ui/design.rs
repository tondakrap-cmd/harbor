//! Shared type, colour and line icons. Geometry is in a 20-point view box.
use super::*;
use egui::{pos2, vec2, Pos2, Rect};

pub(super) fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

pub(super) fn emphasis(text: impl Into<String>) -> RichText {
    RichText::new(text).font(bold(14.0))
}

pub(super) fn mix(a: Color32, b: Color32, amount: f32) -> Color32 {
    let channel = |x: u8, y: u8| egui::lerp(x as f32..=y as f32, amount) as u8;
    Color32::from_rgb(
        channel(a.r(), b.r()),
        channel(a.g(), b.g()),
        channel(a.b(), b.b()),
    )
}

impl Palette {
    pub(super) fn title(self, size: f32) -> FontId {
        if self.terra {
            FontId::new(size + 2.0, FontFamily::Name("serif".into()))
        } else {
            bold(size)
        }
    }

    pub(super) fn action(self, label: &str) -> egui::Button<'static> {
        egui::Button::new(emphasis(label).color(crate::logo::ink_on(self.accent)))
            .fill(self.accent)
            .min_size(vec2(0., 32.))
    }

    pub(super) fn danger(self, label: &str) -> egui::Button<'static> {
        let red = self.severity(Severity::Critical);
        egui::Button::new(emphasis(label).color(red))
            .stroke(Stroke::new(1., mix(self.surface, red, 0.36)))
            .fill(mix(self.surface, red, 0.06))
    }
}

pub(super) fn badge(ui: &mut egui::Ui, p: Palette, text: &str, color: Color32) {
    egui::Frame::new()
        .fill(mix(p.surface, color, 0.1))
        .corner_radius(5)
        .inner_margin(egui::Margin::symmetric(8, 4))
        .show(ui, |ui| {
            ui.label(RichText::new(text).font(bold(12.)).color(color));
        });
}

pub(super) const SEARCH: usize = 14;
pub(super) const CLOCK: usize = 15;
pub(super) const REFRESH: usize = 16;
pub(super) const LOCK: usize = 17;
pub(super) const ARROW: usize = 18;
pub(super) const COLLAPSE: usize = 19;

pub(super) fn icon(p: &egui::Painter, center: Pos2, id: usize, color: Color32) {
    let at = |x, y| center + vec2(x - 10., y - 10.);
    let stroke = Stroke::new(1.55, color);
    let path = |ps: &[(f32, f32)]| {
        p.add(egui::Shape::line(
            ps.iter().map(|&(x, y)| at(x, y)).collect(),
            stroke,
        ));
    };
    let rect = |x, y, w, h| {
        p.rect_stroke(
            Rect::from_min_size(at(x, y), vec2(w, h)),
            1.8,
            stroke,
            egui::StrokeKind::Middle,
        );
    };
    let circle = |x, y, r| {
        p.circle_stroke(at(x, y), r, stroke);
    };
    match id {
        OVERVIEW => {
            rect(2., 2., 6., 8.);
            rect(12., 2., 6., 5.);
            rect(2., 14., 6., 4.);
            rect(12., 11., 6., 7.);
        }
        DATABASES => {
            p.add(egui::epaint::EllipseShape::stroke(
                at(10., 5.),
                vec2(7., 3.),
                stroke,
            ));
            path(&[
                (3., 5.),
                (3., 15.),
                (4., 16.5),
                (7., 17.6),
                (10., 18.),
                (13., 17.6),
                (16., 16.5),
                (17., 15.),
                (17., 5.),
            ]);
            path(&[
                (3., 10.),
                (4., 11.5),
                (7., 12.6),
                (10., 13.),
                (13., 12.6),
                (16., 11.5),
                (17., 10.),
            ]);
        }
        ACCOUNTS => {
            circle(8., 6., 3.5);
            path(&[
                (2., 17.5),
                (2., 15.),
                (4., 13.),
                (6., 12.5),
                (10., 12.5),
                (12., 13.),
                (14., 15.),
                (14., 17.5),
            ]);
            path(&[(14., 3.), (16., 4.), (16.5, 6.), (16., 8.), (14., 9.)]);
            path(&[(15., 12.5), (17., 13.5), (18., 15.), (18., 17.5)]);
        }
        PROCESSES => {
            path(&[
                (1., 10.),
                (5., 10.),
                (8., 2.),
                (12., 18.),
                (15., 10.),
                (19., 10.),
            ]);
        }
        VARIABLES => {
            for (x, y) in [(7., 5.), (13., 15.)] {
                path(&[(2., y), (x - 3., y)]);
                circle(x, y, 2.8);
                path(&[(x + 3., y), (18., y)]);
            }
        }
        HEALTH => {
            path(&[
                (10., 1.5),
                (17., 4.5),
                (17., 10.),
                (16., 13.5),
                (13., 16.5),
                (10., 18.5),
                (7., 16.5),
                (4., 13.5),
                (3., 10.),
                (3., 4.5),
                (10., 1.5),
            ]);
            path(&[(6.5, 9.), (9., 11.5), (13.5, 7.)]);
        }
        SERVICE | CONNECTION => {
            for y in [2., 12.] {
                rect(2., y, 16., 6.);
                path(&[(5., y + 3.), (7., y + 3.)]);
            }
        }
        BACKUPS => {
            rect(2., 3., 16., 4.);
            rect(3.5, 7., 13., 10.);
            path(&[(7., 10.), (13., 10.)]);
        }
        SETTINGS => {
            circle(10., 10., 3.);
            circle(10., 10., 6.8);
            for i in 0..8 {
                let d = Vec2::angled(i as f32 * std::f32::consts::FRAC_PI_4);
                p.line_segment([center + d * 6., center + d * 9.], stroke);
            }
        }
        PERFORMANCE => {
            for (x, y) in [(3., 12.), (9., 7.), (15., 2.)] {
                rect(x, y, 3., 17. - y);
            }
        }
        REPLICATION => {
            rect(7., 2., 6., 5.);
            rect(1., 13., 6., 5.);
            rect(13., 13., 6., 5.);
            path(&[(4., 13.), (4., 10.), (16., 10.), (16., 13.)]);
            path(&[(10., 7.), (10., 10.)]);
        }
        CONSOLE => {
            path(&[(3., 4.), (9., 10.), (3., 16.)]);
            path(&[(10., 16.), (18., 16.)]);
        }
        COMPARE => {
            path(&[(2., 6.), (17., 6.), (13., 2.)]);
            path(&[(18., 14.), (3., 14.), (7., 18.)]);
        }
        SEARCH => {
            circle(8.5, 8.5, 6.);
            path(&[(13., 13.), (18., 18.)]);
        }
        CLOCK => {
            circle(10., 10., 8.);
            path(&[(10., 5.), (10., 10.), (14., 12.)]);
        }
        REFRESH => {
            path(&[(17., 2.), (17., 7.), (12., 7.)]);
            path(&[
                (17., 7.),
                (15., 4.),
                (12., 2.5),
                (8., 2.5),
                (5., 4.),
                (3., 7.),
                (2.5, 10.),
                (3.5, 14.),
                (6., 16.5),
                (10., 17.5),
                (14., 16.5),
                (17., 13.),
            ]);
        }
        LOCK => {
            rect(3.5, 8., 13., 10.);
            path(&[
                (6., 8.),
                (6., 5.),
                (7., 3.),
                (10., 2.),
                (13., 3.),
                (14., 5.),
                (14., 8.),
            ]);
        }
        ARROW => path(&[(7., 5.), (12., 10.), (7., 15.)]),
        COLLAPSE => {
            rect(2., 3., 16., 14.);
            path(&[(8., 3.), (8., 17.)]);
        }
        _ => (),
    }
}

/// Paint a single line in its allotted region; the caller owns the row's tooltip.
pub(super) fn line(ui: &egui::Ui, rect: Rect, text: &str, font: FontId, color: Color32) {
    let mut job = egui::text::LayoutJob::simple_singleline(safe_text(text), font, color);
    job.wrap.max_width = rect.width().max(0.);
    job.wrap.max_rows = 1;
    let galley = ui.fonts(|f| f.layout_job(job));
    ui.painter().galley(
        pos2(rect.left(), rect.center().y - galley.size().y / 2.),
        galley,
        color,
    );
}
