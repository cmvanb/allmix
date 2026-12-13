//! Plain-text hover tooltips for ellipsized labels.

use gpui::{AnyView, App, Context, SharedString, Window, div, prelude::*, px};

use super::theme;

struct TextTooltip(SharedString);

impl Render for TextTooltip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .max_w(px(320.))
            .px(px(8.))
            .py(px(4.))
            .rounded(px(4.))
            .border_1()
            .border_color(theme::panel_edge())
            .bg(theme::lighten(theme::recess(), 0.02))
            .text_size(px(11.))
            .text_color(theme::text())
            .when_some(theme::ui_font(), |tip, family| tip.font_family(family))
            .child(self.0.clone())
    }
}

pub fn text(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text: SharedString = text.into();
    move |_, cx| cx.new(|_| TextTooltip(text.clone())).into()
}
