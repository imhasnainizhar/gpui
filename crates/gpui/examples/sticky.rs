#![cfg_attr(target_family = "wasm", no_main)]

#[path = "example_support/fonts.rs"]
mod example_support;

use gpui::{App, Bounds, Context, Window, WindowBounds, WindowOptions, div, prelude::*, px, size};
use gpui_platform::application;

struct Sticky;

impl Render for Sticky {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("sections")
            .size_full()
            .overflow_y_scroll()
            .bg(gpui::white())
            .children(["Fruit", "Vegetables", "Nuts", "Grains"].map(|name| {
                div()
                    .child(
                        div()
                            .sticky()
                            .top_0()
                            .block_mouse_except_scroll()
                            .px_4()
                            .py_2()
                            .bg(gpui::blue())
                            .text_color(gpui::white())
                            .child(name),
                    )
                    .children((1..=8_usize).map(|row| {
                        div()
                            .id((name, row))
                            .px_4()
                            .py_2()
                            .hover(|this| this.bg(gpui::blue().opacity(0.1)))
                            .child(format!("{name} {row}"))
                    }))
            }))
    }
}

fn run_example() {
    application().run(|cx: &mut App| {
        if !example_support::load_fonts(cx) {
            return;
        }
        let bounds = Bounds::centered(None, size(px(300.), px(400.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            |_, cx| cx.new(|_| Sticky),
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}

#[cfg(not(target_family = "wasm"))]
fn main() {
    run_example();
}

#[cfg(target_family = "wasm")]
#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn start() {
    gpui_platform::web_init();
    run_example();
}
