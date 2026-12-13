use eframe::egui::{self, Color32, Pos2, Rect, Shape, Stroke, Vec2};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Home,
    Waveform,
    Feed,
    Search,
    Heart,
    Library,
    User,
    Settings,
    Play,
    Pause,
    SkipBack,
    SkipForward,
    Stop,
    Shuffle,
    Repeat,
    RepeatOne,
    Volume,
    VolumeMute,
    Plus,
    HeartFilled,
    ChevronLeft,
    ChevronRight,
    ChevronUp,
    ChevronDown,
    Pencil,
    Trash,
    Sun,
    Moon,
    Close,
}

pub fn paint(ui: &egui::Ui, rect: Rect, icon: Icon, color: Color32) {
    let painter = ui.painter();
    let stroke = Stroke::new(1.7, color);
    let size = rect.width().min(rect.height());
    let center = rect.center();
    let pt = |x: f32, y: f32| -> Pos2 {
        Pos2::new(rect.left() + x * rect.width(), rect.top() + y * rect.height())
    };

    match icon {
        Icon::Home => {
            painter.add(Shape::line(
                vec![pt(0.14, 0.52), pt(0.5, 0.17), pt(0.86, 0.52)],
                stroke,
            ));
            painter.add(Shape::line(
                vec![
                    pt(0.25, 0.48),
                    pt(0.25, 0.85),
                    pt(0.75, 0.85),
                    pt(0.75, 0.48),
                ],
                stroke,
            ));
        }
        Icon::Waveform => {
            let bars = [
                (0.16, 0.40, 0.70),
                (0.33, 0.22, 0.88),
                (0.5, 0.12, 0.98),
                (0.67, 0.26, 0.82),
                (0.84, 0.44, 0.66),
            ];
            for (x, top, bottom) in bars {
                painter.rect_filled(
                    Rect::from_min_max(pt(x - 0.045, top), pt(x + 0.045, bottom)),
                    egui::CornerRadius::same(2),
                    color,
                );
            }
        }
        Icon::Feed => {
            // Upright phone outline.
            let phone = Rect::from_min_max(pt(0.25, 0.09), pt(0.75, 0.91));
            painter.rect_stroke(
                phone,
                egui::CornerRadius::same(3),
                stroke,
                egui::StrokeKind::Inside,
            );
        }
        Icon::Search => {
            painter.circle_stroke(pt(0.43, 0.43), size * 0.26, stroke);
            painter.line_segment([pt(0.62, 0.62), pt(0.86, 0.86)], stroke);
        }
        Icon::Heart => {
            painter.add(Shape::closed_line(
                vec![
                    pt(0.5, 0.86),
                    pt(0.17, 0.53),
                    pt(0.09, 0.34),
                    pt(0.16, 0.2),
                    pt(0.32, 0.16),
                    pt(0.5, 0.31),
                    pt(0.68, 0.16),
                    pt(0.84, 0.2),
                    pt(0.91, 0.34),
                    pt(0.83, 0.53),
                ],
                stroke,
            ));
        }
        Icon::Library => {
            painter.line_segment([pt(0.2, 0.3), pt(0.8, 0.3)], stroke);
            painter.line_segment([pt(0.2, 0.5), pt(0.8, 0.5)], stroke);
            painter.line_segment([pt(0.2, 0.7), pt(0.55, 0.7)], stroke);
            painter.circle_filled(pt(0.72, 0.74), size * 0.05, color);
            painter.line_segment([pt(0.79, 0.72), pt(0.79, 0.34)], stroke);
        }
        Icon::User => {
            painter.circle_stroke(pt(0.5, 0.35), size * 0.17, stroke);
            painter.add(Shape::line(
                vec![
                    pt(0.2, 0.86),
                    pt(0.3, 0.68),
                    pt(0.5, 0.6),
                    pt(0.7, 0.68),
                    pt(0.8, 0.86),
                ],
                stroke,
            ));
        }
        Icon::Settings => {
            painter.circle_stroke(center, size * 0.16, stroke);
            for k in 0..8 {
                let angle = k as f32 * std::f32::consts::TAU / 8.0;
                let (sin, cos) = angle.sin_cos();
                let from = center + Vec2::new(cos, sin) * (size * 0.25);
                let to = center + Vec2::new(cos, sin) * (size * 0.36);
                painter.line_segment([from, to], Stroke::new(1.9, color));
            }
        }
        Icon::Play => {
            painter.add(Shape::convex_polygon(
                vec![pt(0.3, 0.15), pt(0.3, 0.85), pt(0.88, 0.5)],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Pause => {
            let r = egui::CornerRadius::same(1);
            painter.rect_filled(Rect::from_min_max(pt(0.33, 0.22), pt(0.44, 0.78)), r, color);
            painter.rect_filled(Rect::from_min_max(pt(0.56, 0.22), pt(0.67, 0.78)), r, color);
        }
        Icon::SkipForward => {
            painter.add(Shape::convex_polygon(
                vec![pt(0.24, 0.17), pt(0.24, 0.83), pt(0.72, 0.5)],
                color,
                Stroke::NONE,
            ));
            let r = egui::CornerRadius::same(1);
            painter.rect_filled(Rect::from_min_max(pt(0.76, 0.17), pt(0.85, 0.83)), r, color);
        }
        Icon::SkipBack => {
            painter.add(Shape::convex_polygon(
                vec![pt(0.76, 0.17), pt(0.76, 0.83), pt(0.28, 0.5)],
                color,
                Stroke::NONE,
            ));
            let r = egui::CornerRadius::same(1);
            painter.rect_filled(Rect::from_min_max(pt(0.15, 0.17), pt(0.24, 0.83)), r, color);
        }
        Icon::Stop => {
            painter.rect_filled(
                Rect::from_min_max(pt(0.3, 0.3), pt(0.7, 0.7)),
                egui::CornerRadius::same(2),
                color,
            );
        }
        Icon::Shuffle => {
            painter.add(Shape::line(
                vec![pt(0.14, 0.28), pt(0.44, 0.28), pt(0.8, 0.72)],
                stroke,
            ));
            painter.add(Shape::line(
                vec![pt(0.14, 0.72), pt(0.44, 0.72), pt(0.8, 0.28)],
                stroke,
            ));
            painter.add(Shape::line(vec![pt(0.68, 0.66), pt(0.8, 0.72), pt(0.74, 0.82)], stroke));
            painter.add(Shape::line(vec![pt(0.68, 0.34), pt(0.8, 0.28), pt(0.74, 0.18)], stroke));
        }
        Icon::Repeat => repeat_icon(painter, rect, stroke, color, false),
        Icon::RepeatOne => repeat_icon(painter, rect, stroke, color, true),
        Icon::Plus => {
            painter.line_segment([pt(0.5, 0.22), pt(0.5, 0.78)], stroke);
            painter.line_segment([pt(0.22, 0.5), pt(0.78, 0.5)], stroke);
        }
        Icon::ChevronLeft => {
            painter.add(Shape::line(
                vec![pt(0.6, 0.2), pt(0.3, 0.5), pt(0.6, 0.8)],
                stroke,
            ));
        }
        Icon::ChevronRight => {
            painter.add(Shape::line(
                vec![pt(0.4, 0.2), pt(0.7, 0.5), pt(0.4, 0.8)],
                stroke,
            ));
        }
        Icon::ChevronUp => {
            painter.add(Shape::line(
                vec![pt(0.2, 0.62), pt(0.5, 0.34), pt(0.8, 0.62)],
                stroke,
            ));
        }
        Icon::ChevronDown => {
            painter.add(Shape::line(
                vec![pt(0.2, 0.38), pt(0.5, 0.66), pt(0.8, 0.38)],
                stroke,
            ));
        }
        Icon::Sun => {
            painter.circle_filled(center, size * 0.155, color);
            for k in 0..8 {
                let angle = k as f32 * std::f32::consts::TAU / 8.0;
                let (sin, cos) = angle.sin_cos();
                let from = center + Vec2::new(cos, sin) * (size * 0.26);
                let to = center + Vec2::new(cos, sin) * (size * 0.37);
                painter.line_segment([from, to], Stroke::new(1.7, color));
            }
        }
        Icon::Moon => {
            // Crescent: an outer disc minus an offset inner disc, built from
            // thin horizontal slices so the fill ignores polygon convexity.
            let ow = rect.left() + 0.47 * rect.width();
            let oy = rect.top() + 0.50 * rect.height();
            let orad = size * 0.34;
            let iw = rect.left() + 0.67 * rect.width();
            let iy = rect.top() + 0.38 * rect.height();
            let irad = size * 0.29;
            let rows = 28;
            let slice = |y0: f32, y1: f32, xa: f32, xb: f32| {
                if xb > xa {
                    painter.rect_filled(
                        Rect::from_min_max(Pos2::new(xa, y0), Pos2::new(xb, y1)),
                        egui::CornerRadius::ZERO,
                        color,
                    );
                }
            };
            for k in 0..rows {
                let y0 = oy - orad + (2.0 * orad) * k as f32 / rows as f32;
                let y1 = oy - orad + (2.0 * orad) * (k as f32 + 1.0) / rows as f32;
                let ym = 0.5 * (y0 + y1);
                let dy = ym - oy;
                if dy.abs() >= orad {
                    continue;
                }
                let half = (orad * orad - dy * dy).sqrt();
                let (mut a, mut b) = (ow - half, ow + half);
                let idy = ym - iy;
                if idy.abs() < irad {
                    let ihalf = (irad * irad - idy * idy).sqrt();
                    let (ia, ib) = (iw - ihalf, iw + ihalf);
                    if ia <= a && ib >= b {
                        continue;
                    } else if ia <= a {
                        a = ib;
                    } else if ib >= b {
                        b = ia;
                    } else {
                        slice(y0, y1, a, ia);
                        a = ib;
                    }
                }
                slice(y0, y1, a, b);
            }
        }
        Icon::Pencil => {
            painter.add(Shape::line(
                vec![pt(0.28, 0.72), pt(0.7, 0.3)],
                stroke,
            ));
            painter.add(Shape::line(
                vec![pt(0.38, 0.84), pt(0.8, 0.42)],
                stroke,
            ));
            painter.add(Shape::line(vec![pt(0.28, 0.72), pt(0.38, 0.84)], stroke));
            painter.add(Shape::line(
                vec![pt(0.34, 0.78), pt(0.18, 0.9)],
                stroke,
            ));
        }
        Icon::Trash => {
            painter.line_segment([pt(0.2, 0.28), pt(0.8, 0.28)], stroke);
            painter.add(Shape::line(
                vec![pt(0.4, 0.28), pt(0.42, 0.18), pt(0.58, 0.18), pt(0.6, 0.28)],
                stroke,
            ));
            painter.add(Shape::line(
                vec![pt(0.28, 0.28), pt(0.32, 0.84), pt(0.68, 0.84), pt(0.72, 0.28)],
                stroke,
            ));
            painter.line_segment([pt(0.44, 0.4), pt(0.46, 0.72)], stroke);
            painter.line_segment([pt(0.56, 0.4), pt(0.54, 0.72)], stroke);
        }
        Icon::Close => {
            painter.line_segment([pt(0.3, 0.3), pt(0.7, 0.7)], stroke);
            painter.line_segment([pt(0.7, 0.3), pt(0.3, 0.7)], stroke);
        }
        Icon::HeartFilled => {
            painter.circle_filled(pt(0.31, 0.36), size * 0.19, color);
            painter.circle_filled(pt(0.69, 0.36), size * 0.19, color);
            painter.add(Shape::convex_polygon(
                vec![pt(0.13, 0.40), pt(0.87, 0.40), pt(0.5, 0.88)],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Volume => {
            painter.add(Shape::convex_polygon(
                vec![
                    pt(0.08, 0.39),
                    pt(0.24, 0.39),
                    pt(0.42, 0.2),
                    pt(0.42, 0.8),
                    pt(0.24, 0.61),
                    pt(0.08, 0.61),
                ],
                color,
                Stroke::NONE,
            ));
            for (radius, spread) in [(0.12f32, 0.85f32), (0.26, 0.85)] {
                let mut pts = Vec::new();
                for i in 0..=10 {
                    let a = -spread + 2.0 * spread * (i as f32 / 10.0);
                    pts.push(Pos2::new(
                        rect.left() + 0.45 * rect.width() + radius * rect.width() * a.cos(),
                        rect.top() + 0.5 * rect.height() + radius * rect.width() * a.sin(),
                    ));
                }
                painter.add(Shape::line(pts, Stroke::new(1.7, color)));
            }
        }
        Icon::VolumeMute => {
            painter.add(Shape::convex_polygon(
                vec![
                    pt(0.08, 0.39),
                    pt(0.24, 0.39),
                    pt(0.42, 0.2),
                    pt(0.42, 0.8),
                    pt(0.24, 0.61),
                    pt(0.08, 0.61),
                ],
                color,
                Stroke::NONE,
            ));
            painter.line_segment([pt(0.58, 0.35), pt(0.86, 0.65)], stroke);
            painter.line_segment([pt(0.86, 0.35), pt(0.58, 0.65)], stroke);
        }
    }
}

// Open rounded loop with an arrow at the top-right gap; the "1" is only drawn
// for repeat-one so both modes share the same silhouette.
fn repeat_icon(painter: &egui::Painter, rect: Rect, stroke: Stroke, color: Color32, digit: bool) {
    let w = rect.width();
    let h = rect.height();
    let x0 = rect.left() + 0.10 * w;
    let x1 = rect.left() + 0.90 * w;
    let y0 = rect.top() + 0.26 * h;
    let y1 = rect.top() + 0.74 * h;
    let r = 0.20 * w;
    let mut pts: Vec<Pos2> = vec![Pos2::new(x1, y0 + 0.40 * (y1 - y0)), Pos2::new(x1, y1 - r)];
    arc(&mut pts, x1 - r, y1 - r, r, 0.0, std::f32::consts::FRAC_PI_2);
    pts.push(Pos2::new(x0 + r, y1));
    arc(&mut pts, x0 + r, y1 - r, r, std::f32::consts::FRAC_PI_2, std::f32::consts::PI);
    pts.push(Pos2::new(x0, y0 + r));
    arc(
        &mut pts,
        x0 + r,
        y0 + r,
        r,
        std::f32::consts::PI,
        std::f32::consts::PI + std::f32::consts::FRAC_PI_2,
    );
    let arrow_base = x1 - 0.20 * w;
    pts.push(Pos2::new(arrow_base, y0));
    painter.add(Shape::line(pts, stroke));
    painter.add(Shape::line(
        vec![
            Pos2::new(arrow_base - 0.10 * w, y0 - 0.12 * h),
            Pos2::new(x1, y0),
            Pos2::new(arrow_base - 0.10 * w, y0 + 0.12 * h),
        ],
        stroke,
    ));
    if digit {
        let digit_stroke = Stroke::new(2.0, color);
        painter.line_segment(
            [
                Pos2::new(rect.left() + 0.50 * w, rect.top() + 0.40 * h),
                Pos2::new(rect.left() + 0.50 * w, rect.top() + 0.62 * h),
            ],
            digit_stroke,
        );
        painter.line_segment(
            [
                Pos2::new(rect.left() + 0.40 * w, rect.top() + 0.47 * h),
                Pos2::new(rect.left() + 0.50 * w, rect.top() + 0.40 * h),
            ],
            digit_stroke,
        );
    }
}

fn arc(pts: &mut Vec<Pos2>, cx: f32, cy: f32, r: f32, a0: f32, a1: f32) {
    for i in 0..=4 {
        let a = a0 + (a1 - a0) * (i as f32 / 4.0);
        pts.push(Pos2::new(cx + r * a.cos(), cy + r * a.sin()));
    }
}
