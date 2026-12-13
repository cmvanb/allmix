//! The Mixer tab: every section's strips side by side in one horizontally scrolling row.

use gpui::{AnyElement, Context, div, prelude::*, px};

use super::{Console, strip, theme};
use crate::domain::view::Section;

pub fn render(console: &Console, cx: &mut Context<Console>) -> AnyElement {
    let mut groups = Vec::new();
    for section in Section::ALL {
        let shown = console
            .mixer
            .strips(section, &console.filters, &console.order);
        if shown.is_empty() {
            continue;
        }
        let strips: Vec<AnyElement> = shown
            .iter()
            .map(|&s| {
                let first = shown.iter().position(|o| o.key() == s.key()).unwrap_or(0);
                strip::render(console, s, first, cx)
            })
            .collect();
        groups.push(group(section, strips));
    }
    if groups.is_empty() {
        return super::centered_note("Nothing to show with this filter").into_any_element();
    }
    div()
        .id("strips")
        .size_full()
        .overflow_x_scroll()
        .track_scroll(&console.scroll)
        .flex()
        .gap(px(14.))
        .p(px(6.))
        .children(groups)
        .into_any_element()
}

/// A section's strips under a label in the section's color.
fn group(section: Section, strips: Vec<AnyElement>) -> AnyElement {
    let label = div()
        .px(px(2.))
        .text_size(px(10.))
        .line_height(px(12.))
        .font_weight(gpui::FontWeight::BOLD)
        .text_color(theme::accent(section))
        .child(section.label().to_uppercase());
    div()
        .flex()
        .flex_col()
        .flex_none()
        .h_full()
        .gap(px(4.))
        .child(label)
        .child(div().flex().flex_1().min_h_0().gap(px(4.)).children(strips))
        .into_any_element()
}
