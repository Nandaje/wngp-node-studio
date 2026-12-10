use gpui::prelude::*;
use gpui::{
    div, point, px, rgb, size, Bounds, Div, PathBuilder, Pixels, Point, RenderImage, Window,
};
use image::{Frame, Rgba, RgbaImage};
use std::sync::{Arc, OnceLock};

const BORDER: u32 = 0x171717;
const SOCKET: u32 = 0xa8bec7;

pub(crate) fn control(
    id: impl Into<gpui::ElementId>,
    label: impl IntoElement,
) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .h(px(26.0))
        .min_w(px(27.0))
        .px_2()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(5.0))
        .bg(rgb(0x2c2c2f))
        .hover(|style| style.bg(rgb(0x404044)))
        .cursor_pointer()
        .child(label)
}

pub(crate) fn port(x: f32, y: f32, zoom: f32) -> Div {
    let diameter = (10.0 * zoom).max(6.0);
    div()
        .absolute()
        .left(px(x * zoom - diameter * 0.5))
        .top(px(y * zoom - diameter * 0.5))
        .size(px(diameter))
        .rounded_full()
        .border_1()
        .border_color(rgb(BORDER))
        .bg(rgb(SOCKET))
}

pub(crate) fn paint_grid(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    offset: Point<Pixels>,
    spacing: f32,
) {
    const DOTS: u32 = 16;
    const CELL: u32 = 32;
    const SIDE: u32 = DOTS * CELL;
    static DENSE: OnceLock<Arc<RenderImage>> = OnceLock::new();
    static NORMAL: OnceLock<Arc<RenderImage>> = OnceLock::new();
    static SPARSE: OnceLock<Arc<RenderImage>> = OnceLock::new();
    let (cache, dot_width) = if spacing <= 18.0 {
        (&DENSE, 3)
    } else if spacing <= 34.0 {
        (&NORMAL, 2)
    } else {
        (&SPARSE, 1)
    };
    let tile = cache.get_or_init(|| {
        let mut pixels = RgbaImage::new(SIDE, SIDE);
        for y in (0..SIDE).step_by(CELL as usize) {
            for x in (0..SIDE).step_by(CELL as usize) {
                for dy in 0..dot_width {
                    for dx in 0..dot_width {
                        // GPUI takes the pixel bytes in BGRA order.
                        pixels.put_pixel(x + dx, y + dy, Rgba([0x3a, 0x33, 0x33, 0xff]));
                    }
                }
            }
        }
        Arc::new(RenderImage::new([Frame::new(pixels)]))
    });
    let tile_side = spacing * DOTS as f32;
    let tile_size = size(px(tile_side), px(tile_side));
    // The partial tile before the viewport keeps the dots aligned to the world while panning.
    let mut x = f32::from(offset.x).rem_euclid(tile_side) - tile_side;
    let start_y = f32::from(offset.y).rem_euclid(tile_side) - tile_side;
    while x < f32::from(bounds.size.width) {
        let mut y = start_y;
        while y < f32::from(bounds.size.height) {
            let _ = window.paint_image(
                Bounds::new(bounds.origin + point(px(x), px(y)), tile_size),
                Default::default(),
                tile.clone(),
                0,
                false,
            );
            y += tile_side;
        }
        x += tile_side;
    }
}

fn link_bend(from: Point<Pixels>, to: Point<Pixels>) -> Pixels {
    px((f32::from((to.x - from.x).abs()) * 0.5).clamp(28.0, 120.0))
}

pub(crate) fn paint_link(window: &mut Window, from: Point<Pixels>, to: Point<Pixels>, color: u32) {
    let bend = link_bend(from, to);
    let mut path = PathBuilder::stroke(px(1.8));
    path.move_to(from);
    path.cubic_bezier_to(to, point(from.x + bend, from.y), point(to.x - bend, to.y));
    if let Ok(path) = path.build() {
        window.paint_path(path, rgb(color));
    }
}

pub(crate) fn link_bounds(from: Point<Pixels>, to: Point<Pixels>) -> Bounds<Pixels> {
    let bend = link_bend(from, to);
    let left = from.x.min(to.x - bend) - px(2.0);
    let right = to.x.max(from.x + bend) + px(2.0);
    let top = from.y.min(to.y) - px(2.0);
    let bottom = from.y.max(to.y) + px(2.0);
    Bounds::new(point(left, top), size(right - left, bottom - top))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wire_culling_keeps_crossing_and_curving_links() {
        let viewport = Bounds::new(point(px(0.0), px(0.0)), size(px(100.0), px(100.0)));
        assert!(viewport.intersects(&link_bounds(
            point(px(-20.0), px(20.0)),
            point(px(120.0), px(40.0))
        )));
        assert!(viewport.intersects(&link_bounds(
            point(px(-1.0), px(20.0)),
            point(px(-5.0), px(40.0))
        )));
        assert!(!viewport.intersects(&link_bounds(
            point(px(-60.0), px(20.0)),
            point(px(-90.0), px(40.0))
        )));
    }
}
