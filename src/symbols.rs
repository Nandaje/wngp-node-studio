use gpui::{div, prelude::*, App, Div};
use std::borrow::Cow;

pub const ADD: char = '\u{e145}';
pub const REMOVE: char = '\u{e15b}';
pub const CLOSE: char = '\u{e5cd}';
pub const SETTINGS: char = '\u{e8b8}';
pub const PALETTE: char = '\u{e40a}';
pub const CABLE: char = '\u{efe6}';
pub const KEYBOARD: char = '\u{e312}';
pub const EXTENSION: char = '\u{e87b}';
pub const INFO: char = '\u{e88e}';
pub const NODES: char = '\u{e97a}';
pub const MODELS: char = '\u{f720}';
pub const GUIDE: char = '\u{ea19}';
pub const TERMINAL: char = '\u{eb8e}';
pub const SELECT: char = '\u{e762}';
pub const PAN: char = '\u{e925}';
pub const INSPECTOR: char = '\u{e429}';
pub const FRAME: char = '\u{ea10}';
pub const AGENT: char = '\u{f06c}';
pub const PLAY: char = '\u{e037}';
pub const STOP: char = '\u{e047}';
pub const DOWN: char = '\u{e313}';
pub const SEND: char = '\u{e5d8}';

const FAMILY: &str = "Material Symbols Rounded";

pub fn register(cx: &App) {
    if let Err(error) = cx
        .text_system()
        .add_fonts(vec![Cow::Borrowed(include_bytes!(
            "../ui/icons/MaterialSymbolsRounded.ttf"
        ))])
    {
        eprintln!("Could not load Material Symbols Rounded: {error}");
    }
}

pub fn icon(glyph: char) -> Div {
    div()
        .font_family(FAMILY)
        .flex_none()
        .child(glyph.to_string())
}
