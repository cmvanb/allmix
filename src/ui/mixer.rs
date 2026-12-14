//! The Mixer tab: every section's strips side by side in one horizontally scrolling row.

use gpui::{AnyElement, Context, div, prelude::*, px};

use super::{Cards, Console, strip, theme};
use crate::domain::model::NodeId;
use crate::domain::view::Section;

/// Space between neighboring strips of a section.
pub const STRIP_GAP: f32 = 4.;

pub fn render(console: &Console, cx: &mut Context<Console>) -> AnyElement {
    console.cards.borrow_mut().clear();
    let mut groups = Vec::new();
    for section in Section::ALL {
        let shown = console
            .mixer
            .strips(section, &console.filters, &console.order);
        if shown.is_empty() {
            continue;
        }
        let nodes: Vec<NodeId> = shown.iter().map(|s| s.node()).collect();
        let strips: Vec<AnyElement> = shown
            .iter()
            .enumerate()
            .map(|(index, &s)| strip::render(console, s, index, cx))
            .collect();
        groups.push(group(section, strips, nodes, console.cards.clone()));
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

/// A section's strips under a label in the section's color. Laying them out records where
/// each card is, so a press on a label knows what it picked up.
fn group(
    section: Section,
    strips: Vec<AnyElement>,
    nodes: Vec<NodeId>,
    cards: Cards,
) -> AnyElement {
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
        .child(
            div()
                .flex()
                .flex_1()
                .min_h_0()
                .gap(px(STRIP_GAP))
                .children(strips)
                .on_children_prepainted(move |bounds, _, _| {
                    let mut cards = cards.borrow_mut();
                    cards.extend(nodes.iter().copied().zip(bounds));
                }),
        )
        .into_any_element()
}
