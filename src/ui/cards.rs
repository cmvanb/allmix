//! The Configuration tab: one compact card per sound card with its profile list.

use gpui::{AnyElement, Context, div, prelude::*, px};

use super::{Console, menu, theme};
use crate::domain::model::{Card, Command, Profile};
use crate::domain::view::Tab;

const CARD_W: f32 = 260.;

pub fn render(console: &Console, cx: &mut Context<Console>) -> AnyElement {
    let cards: Vec<AnyElement> = console
        .mixer
        .cards
        .values()
        .map(|card| render_card(card, cx))
        .collect();
    if cards.is_empty() {
        return super::centered_note("No sound cards").into_any_element();
    }
    div()
        .id("cards")
        .size_full()
        .overflow_y_scroll()
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_start()
                .gap(px(6.))
                .p(px(6.))
                .children(cards),
        )
        .into_any_element()
}

fn render_card(card: &Card, cx: &mut Context<Console>) -> AnyElement {
    let lit = theme::tab_accent(Tab::Configuration);
    let id = card.id;
    let rows = profiles_by_priority(card)
        .into_iter()
        .enumerate()
        .map(|(i, profile)| {
            let selected = card.active_profile.as_deref() == Some(profile.name.as_str());
            let label = if profile.available {
                profile.description.clone()
            } else {
                format!("{} · unavailable", profile.description)
            };
            let name = profile.name.clone();
            menu::choice(("profile", i), label, selected, profile.available, lit).when(
                profile.available && !selected,
                |row| {
                    row.on_click(cx.listener(move |console, _, _, _| {
                        console.send(Some(Command::SetProfile(id, name.clone())));
                    }))
                },
            )
        });
    div()
        .id(("card", id.0 as usize))
        .flex()
        .flex_col()
        .gap(px(1.))
        .w(px(CARD_W))
        .p(px(6.))
        .rounded(px(4.))
        .border_1()
        .border_color(theme::panel_edge())
        .bg(theme::panel())
        .text_size(px(12.))
        .child(
            div()
                .px(px(6.))
                .py(px(4.))
                .mb(px(4.))
                .rounded(px(2.))
                .bg(theme::recess())
                .border_l_2()
                .border_color(lit)
                .child(
                    div()
                        .truncate()
                        .font_weight(gpui::FontWeight::BOLD)
                        .child(card.description.clone()),
                )
                .child(
                    div()
                        .truncate()
                        .text_size(px(9.5))
                        .text_color(theme::text_faint())
                        .child(card.name.clone()),
                ),
        )
        .child(menu::heading("PROFILE"))
        .children(rows)
        .into_any_element()
}

/// Most preferred first, as the server ranks them.
fn profiles_by_priority(card: &Card) -> Vec<&Profile> {
    let mut profiles: Vec<&Profile> = card.profiles.iter().collect();
    profiles.sort_by_key(|p| std::cmp::Reverse(p.priority));
    profiles
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::model::CardId;

    fn profile(name: &str, priority: u32) -> Profile {
        Profile {
            name: name.into(),
            description: name.into(),
            available: true,
            priority,
        }
    }

    #[test]
    fn profiles_are_listed_by_descending_priority() {
        let card = Card {
            id: CardId(1),
            name: "card".into(),
            description: "Card".into(),
            profiles: vec![
                profile("off", 0),
                profile("stereo", 6500),
                profile("mono", 1),
            ],
            active_profile: None,
            ports: vec![],
        };
        let names: Vec<_> = profiles_by_priority(&card)
            .iter()
            .map(|p| p.name.as_str())
            .collect();
        assert_eq!(names, ["stereo", "mono", "off"]);
    }
}
