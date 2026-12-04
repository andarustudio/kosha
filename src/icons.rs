use egui::{Color32, CornerRadius, Pos2, Rect, Stroke, Vec2};

/// Vector icon set modeled directly on Lucide icons (https://lucide.dev/, 24x24 grid, 2px stroke).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LucideIcon {
    ClipboardList,
    SlidersHorizontal,
    Settings,
    Info,
    Sun,
    Moon,
    Link2,
    ExternalLink,
    ShieldCheck,
    Terminal,
    Plus,
    Trash2,
    Pencil,
    RotateCcw,
    Download,
    Upload,
    FolderOpen,
}

#[cfg(test)]
impl LucideIcon {
    pub fn all() -> [LucideIcon; 17] {
        [
            LucideIcon::ClipboardList,
            LucideIcon::SlidersHorizontal,
            LucideIcon::Settings,
            LucideIcon::Info,
            LucideIcon::Sun,
            LucideIcon::Moon,
            LucideIcon::Link2,
            LucideIcon::ExternalLink,
            LucideIcon::ShieldCheck,
            LucideIcon::Terminal,
            LucideIcon::Plus,
            LucideIcon::Trash2,
            LucideIcon::Pencil,
            LucideIcon::RotateCcw,
            LucideIcon::Download,
            LucideIcon::Upload,
            LucideIcon::FolderOpen,
        ]
    }
}

/// Draw a Lucide-style vector icon inside `rect` using a proportional stroke on a 24x24 grid.
pub fn paint_lucide_icon(painter: &egui::Painter, rect: Rect, icon: LucideIcon, color: Color32) {
    let side = rect.width().min(rect.height()).max(8.0);
    let box_rect = Rect::from_center_size(rect.center(), Vec2::splat(side));
    let sw = (side * (2.0 / 24.0)).clamp(1.25, 2.0);
    let stroke = Stroke::new(sw, color);
    let r_sm = (side * (1.2 / 24.0)).round().max(1.0) as u8;

    let pt = |x: f32, y: f32| -> Pos2 {
        Pos2::new(
            box_rect.left() + (x / 24.0) * side,
            box_rect.top() + (y / 24.0) * side,
        )
    };
    let box_24 = |x0: f32, y0: f32, x1: f32, y1: f32| -> Rect {
        Rect::from_min_max(pt(x0, y0), pt(x1, y1))
    };
    let line = |x0: f32, y0: f32, x1: f32, y1: f32| {
        painter.line_segment([pt(x0, y0), pt(x1, y1)], stroke);
    };
    let polyline = |pts: &[(f32, f32)]| {
        for pair in pts.windows(2) {
            line(pair[0].0, pair[0].1, pair[1].0, pair[1].1);
        }
    };

    match icon {
        LucideIcon::ClipboardList => {
            painter.rect_stroke(
                box_24(8.0, 2.5, 16.0, 6.0),
                CornerRadius::same(r_sm),
                stroke,
                egui::StrokeKind::Middle,
            );
            polyline(&[
                (8.0, 4.2),
                (5.2, 4.2),
                (4.2, 5.2),
                (4.2, 20.5),
                (5.2, 21.5),
                (18.8, 21.5),
                (19.8, 20.5),
                (19.8, 5.2),
                (18.8, 4.2),
                (16.0, 4.2),
            ]);
            line(8.0, 11.0, 9.0, 11.0);
            line(12.0, 11.0, 16.5, 11.0);
            line(8.0, 16.0, 9.0, 16.0);
            line(12.0, 16.0, 16.5, 16.0);
        }
        LucideIcon::SlidersHorizontal => {
            line(3.0, 4.0, 10.0, 4.0);
            line(14.0, 4.0, 21.0, 4.0);
            line(10.0, 2.0, 10.0, 6.0);

            line(3.0, 12.0, 12.0, 12.0);
            line(16.0, 12.0, 21.0, 12.0);
            line(16.0, 10.0, 16.0, 14.0);

            line(3.0, 20.0, 8.0, 20.0);
            line(12.0, 20.0, 21.0, 20.0);
            line(8.0, 18.0, 8.0, 22.0);
        }
        LucideIcon::Settings => {
            let center = pt(12.0, 12.0);
            painter.circle_stroke(center, side * (3.2 / 24.0), stroke);
            painter.circle_stroke(center, side * (6.6 / 24.0), stroke);
            for i in 0..8 {
                let ang = (i as f32) * std::f32::consts::FRAC_PI_4;
                let (sin_a, cos_a) = ang.sin_cos();
                let p0 = Pos2::new(
                    center.x + cos_a * side * (6.8 / 24.0),
                    center.y + sin_a * side * (6.8 / 24.0),
                );
                let p1 = Pos2::new(
                    center.x + cos_a * side * (9.8 / 24.0),
                    center.y + sin_a * side * (9.8 / 24.0),
                );
                painter.line_segment([p0, p1], stroke);
            }
        }
        LucideIcon::Info => {
            painter.circle_stroke(pt(12.0, 12.0), side * (9.5 / 24.0), stroke);
            line(12.0, 16.0, 12.0, 11.5);
            painter.circle_filled(pt(12.0, 8.0), (sw * 0.65).max(1.0), color);
        }
        LucideIcon::Sun => {
            let center = pt(12.0, 12.0);
            painter.circle_stroke(center, side * (4.2 / 24.0), stroke);
            for i in 0..8 {
                let ang = (i as f32) * std::f32::consts::FRAC_PI_4;
                let (sin_a, cos_a) = ang.sin_cos();
                let p0 = Pos2::new(
                    center.x + cos_a * side * (7.2 / 24.0),
                    center.y + sin_a * side * (7.2 / 24.0),
                );
                let p1 = Pos2::new(
                    center.x + cos_a * side * (9.6 / 24.0),
                    center.y + sin_a * side * (9.6 / 24.0),
                );
                painter.line_segment([p0, p1], stroke);
            }
        }
        LucideIcon::Moon => {
            polyline(&[
                (12.0, 3.0),
                (9.2, 5.2),
                (8.5, 9.0),
                (9.8, 12.8),
                (12.8, 15.0),
                (16.8, 15.6),
                (20.5, 13.8),
                (19.2, 17.5),
                (16.0, 20.0),
                (12.0, 20.8),
                (7.8, 19.6),
                (4.6, 16.4),
                (3.4, 12.2),
                (4.5, 7.8),
                (7.6, 4.5),
                (12.0, 3.0),
            ]);
        }
        LucideIcon::Link2 => {
            polyline(&[
                (9.0, 7.0),
                (5.2, 7.0),
                (3.0, 9.0),
                (2.2, 12.0),
                (3.0, 15.0),
                (5.2, 17.0),
                (9.0, 17.0),
            ]);
            polyline(&[
                (15.0, 7.0),
                (18.8, 7.0),
                (21.0, 9.0),
                (21.8, 12.0),
                (21.0, 15.0),
                (18.8, 17.0),
                (15.0, 17.0),
            ]);
            line(8.0, 12.0, 16.0, 12.0);
        }
        LucideIcon::ExternalLink => {
            line(15.0, 3.0, 21.0, 3.0);
            line(21.0, 3.0, 21.0, 9.0);
            line(10.0, 14.0, 21.0, 3.0);
            polyline(&[
                (18.0, 13.0),
                (18.0, 19.0),
                (17.0, 20.6),
                (15.5, 21.0),
                (5.0, 21.0),
                (3.5, 20.2),
                (3.0, 19.0),
                (3.0, 8.5),
                (3.6, 7.0),
                (5.0, 6.0),
                (11.0, 6.0),
            ]);
        }
        LucideIcon::ShieldCheck => {
            polyline(&[
                (12.0, 2.5),
                (19.5, 5.5),
                (19.5, 11.5),
                (17.5, 16.8),
                (12.0, 21.5),
                (6.5, 16.8),
                (4.5, 11.5),
                (4.5, 5.5),
                (12.0, 2.5),
            ]);
            polyline(&[(8.8, 12.2), (11.2, 14.6), (15.6, 9.6)]);
        }
        LucideIcon::Terminal => {
            painter.rect_stroke(
                box_24(3.0, 4.0, 21.0, 20.0),
                CornerRadius::same(r_sm),
                stroke,
                egui::StrokeKind::Middle,
            );
            polyline(&[(7.0, 10.0), (10.5, 13.0), (7.0, 16.0)]);
            line(12.5, 16.0, 17.0, 16.0);
        }
        LucideIcon::Plus => {
            line(12.0, 5.0, 12.0, 19.0);
            line(5.0, 12.0, 19.0, 12.0);
        }
        LucideIcon::Trash2 => {
            line(3.5, 6.0, 20.5, 6.0);
            polyline(&[(8.5, 6.0), (8.5, 3.5), (15.5, 3.5), (15.5, 6.0)]);
            polyline(&[(5.5, 6.0), (6.5, 20.5), (17.5, 20.5), (18.5, 6.0)]);
            line(10.0, 10.5, 10.0, 16.5);
            line(14.0, 10.5, 14.0, 16.5);
        }
        LucideIcon::Pencil => {
            polyline(&[
                (17.0, 3.5),
                (20.5, 7.0),
                (7.5, 20.0),
                (3.5, 20.5),
                (4.0, 16.5),
                (17.0, 3.5),
            ]);
            line(14.0, 6.5, 17.5, 10.0);
        }
        LucideIcon::RotateCcw => {
            polyline(&[(3.0, 4.5), (3.0, 10.0), (8.5, 10.0)]);
            polyline(&[
                (3.5, 10.0),
                (6.0, 5.8),
                (10.5, 3.8),
                (15.5, 4.2),
                (19.2, 7.5),
                (20.5, 12.0),
                (19.2, 16.8),
                (15.2, 19.8),
                (10.2, 20.0),
                (5.8, 17.5),
            ]);
        }
        LucideIcon::Download => {
            line(12.0, 3.5, 12.0, 15.0);
            polyline(&[(7.5, 10.8), (12.0, 15.3), (16.5, 10.8)]);
            polyline(&[(4.0, 16.5), (4.0, 20.0), (20.0, 20.0), (20.0, 16.5)]);
        }
        LucideIcon::Upload => {
            line(12.0, 15.0, 12.0, 3.5);
            polyline(&[(7.5, 8.0), (12.0, 3.5), (16.5, 8.0)]);
            polyline(&[(4.0, 16.5), (4.0, 20.0), (20.0, 20.0), (20.0, 16.5)]);
        }
        LucideIcon::FolderOpen => {
            polyline(&[
                (3.0, 19.0),
                (3.0, 5.5),
                (4.0, 4.5),
                (9.2, 4.5),
                (11.2, 7.2),
                (19.5, 7.2),
                (20.5, 8.2),
                (20.5, 10.5),
            ]);
            polyline(&[
                (3.0, 19.0),
                (5.2, 11.2),
                (21.5, 11.2),
                (19.0, 19.0),
                (3.0, 19.0),
            ]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_lucide_icons_render_without_panic() {
        let ctx = egui::Context::default();
        let raw_input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(400.0, 200.0))),
            ..Default::default()
        };
        let _ = ctx.run(raw_input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                for icon in LucideIcon::all() {
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(16.0), egui::Sense::hover());
                    paint_lucide_icon(ui.painter(), rect, icon, Color32::BLACK);
                }
            });
        });
    }
}
