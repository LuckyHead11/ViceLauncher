use gpui::{AnyElement, Context};

use super::super::app::LauncherApp;
use super::super::palette::Palette;

pub fn render(_app: &LauncherApp, p: &Palette, _cx: &mut Context<LauncherApp>) -> AnyElement {
    super::placeholder("PORTS", "Port catalogue", p)
}
