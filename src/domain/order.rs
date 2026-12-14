//! The user's strip order per section, keyed by names that survive server restarts.

use std::collections::BTreeMap;

use super::view::Section;

/// Every key ever placed, per section; keys of hidden or absent strips keep their place.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Order {
    saved: BTreeMap<Section, Vec<String>>,
}

impl Order {
    /// Sorts `items` by their place in the order. The sort is stable, so items sharing a key,
    /// and items the order has never seen, keep their incoming order.
    pub fn arrange<T>(&self, section: Section, items: &mut [T], key: impl Fn(&T) -> &str) {
        let saved = self.keys(section);
        items.sort_by_cached_key(|item| {
            saved
                .iter()
                .position(|k| k == key(item))
                .unwrap_or(usize::MAX)
        });
    }

    /// Moves `dragged` to the place of `target`, given the keys `shown` on screen.
    pub fn move_onto(&mut self, section: Section, shown: &[&str], dragged: &str, target: &str) {
        let saved = self.saved.entry(section).or_default();
        for &key in shown {
            if !saved.iter().any(|k| k == key) {
                saved.push(key.to_owned());
            }
        }
        let from = saved.iter().position(|k| k == dragged);
        let to = saved.iter().position(|k| k == target);
        if let (Some(from), Some(to)) = (from, to) {
            let key = saved.remove(from);
            saved.insert(to, key);
        }
    }

    /// Moves `dragged` so it shows at `index` among the keys `shown` on screen.
    pub fn move_to(&mut self, section: Section, shown: &[&str], dragged: &str, index: usize) {
        let Some(&target) = shown.get(index).or(shown.last()) else {
            return;
        };
        self.move_onto(section, shown, dragged, target);
    }

    pub fn keys(&self, section: Section) -> &[String] {
        self.saved.get(&section).map_or(&[], Vec::as_slice)
    }

    pub fn set_keys(&mut self, section: Section, keys: Vec<String>) {
        self.saved.insert(section, keys);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::model::{
        Device, DeviceId, DeviceKind, Direction, Event, Mixer, Stream, StreamId, StreamKind,
    };
    use crate::domain::view::{DeviceFilter, Filters, Section, Strip};
    use crate::domain::volume::ChannelVolumes;

    fn sink(index: u32, name: &str) -> Event {
        output_device(index, name, DeviceKind::Hardware)
    }

    fn virtual_sink(index: u32, name: &str) -> Event {
        output_device(index, name, DeviceKind::Virtual)
    }

    fn output_device(index: u32, name: &str, kind: DeviceKind) -> Event {
        Event::DeviceChanged(Device {
            id: DeviceId {
                direction: Direction::Output,
                index,
            },
            name: name.into(),
            description: String::new(),
            kind,
            volume: ChannelVolumes::default(),
            muted: false,
            ports: vec![],
            active_port: None,
            card: None,
            formats: None,
        })
    }

    fn playback(index: u32, app_name: &str) -> Event {
        Event::StreamChanged(Stream {
            id: StreamId {
                direction: Direction::Output,
                index,
            },
            app_name: app_name.into(),
            title: String::new(),
            icon_name: None,
            kind: StreamKind::Application,
            volume: None,
            muted: false,
            device: None,
        })
    }

    fn mixer(events: impl IntoIterator<Item = Event>) -> Mixer {
        let mut mixer = Mixer::default();
        events.into_iter().for_each(|e| mixer.apply(e));
        mixer
    }

    fn shown(mixer: &Mixer, filters: &Filters, order: &Order, section: Section) -> Vec<String> {
        mixer
            .strips(section, filters, order)
            .into_iter()
            .map(|s| s.key().to_owned())
            .collect()
    }

    fn drag(
        mixer: &Mixer,
        filters: &Filters,
        order: &mut Order,
        section: Section,
        dragged: &str,
        target: &str,
    ) {
        let keys = shown(mixer, filters, order, section);
        let keys: Vec<&str> = keys.iter().map(String::as_str).collect();
        order.move_onto(section, &keys, dragged, target);
    }

    #[test]
    fn dragging_a_strip_right_lands_it_after_the_target() {
        let m = mixer([sink(1, "a"), sink(2, "b"), sink(3, "c")]);
        let filters = Filters::default();
        let mut order = Order::default();
        drag(&m, &filters, &mut order, Section::Outputs, "a", "b");
        assert_eq!(
            shown(&m, &filters, &order, Section::Outputs),
            ["b", "a", "c"]
        );
    }

    #[test]
    fn dragging_a_strip_left_lands_it_before_the_target() {
        let m = mixer([sink(1, "a"), sink(2, "b"), sink(3, "c")]);
        let filters = Filters::default();
        let mut order = Order::default();
        drag(&m, &filters, &mut order, Section::Outputs, "c", "b");
        assert_eq!(
            shown(&m, &filters, &order, Section::Outputs),
            ["a", "c", "b"]
        );
    }

    fn drop_at(
        mixer: &Mixer,
        filters: &Filters,
        order: &mut Order,
        section: Section,
        dragged: &str,
        index: usize,
    ) {
        let keys = shown(mixer, filters, order, section);
        let keys: Vec<&str> = keys.iter().map(String::as_str).collect();
        order.move_to(section, &keys, dragged, index);
    }

    #[test]
    fn dropping_at_a_slot_lands_the_strip_at_that_index() {
        let m = mixer([sink(1, "a"), sink(2, "b"), sink(3, "c"), sink(4, "d")]);
        let filters = Filters::default();
        let mut order = Order::default();
        drop_at(&m, &filters, &mut order, Section::Outputs, "a", 2);
        assert_eq!(
            shown(&m, &filters, &order, Section::Outputs),
            ["b", "c", "a", "d"]
        );
        drop_at(&m, &filters, &mut order, Section::Outputs, "d", 0);
        assert_eq!(
            shown(&m, &filters, &order, Section::Outputs),
            ["d", "b", "c", "a"]
        );
    }

    #[test]
    fn dropping_at_its_own_slot_or_past_the_end_keeps_the_order_sane() {
        let m = mixer([sink(1, "a"), sink(2, "b"), sink(3, "c")]);
        let filters = Filters::default();
        let mut order = Order::default();
        drop_at(&m, &filters, &mut order, Section::Outputs, "b", 1);
        assert_eq!(
            shown(&m, &filters, &order, Section::Outputs),
            ["a", "b", "c"]
        );
        drop_at(&m, &filters, &mut order, Section::Outputs, "a", 9);
        assert_eq!(
            shown(&m, &filters, &order, Section::Outputs),
            ["b", "c", "a"]
        );
    }

    #[test]
    fn dropping_at_a_slot_skips_hidden_strips() {
        let m = mixer([
            sink(1, "a"),
            virtual_sink(2, "hidden"),
            sink(3, "b"),
            sink(4, "c"),
        ]);
        let all = Filters::default();
        let mut hardware = Filters::default();
        hardware.set_device(Direction::Output, DeviceFilter::Hardware);
        let mut order = Order::default();
        drop_at(&m, &all, &mut order, Section::Outputs, "a", 0);
        drop_at(&m, &hardware, &mut order, Section::Outputs, "c", 1);
        assert_eq!(
            shown(&m, &hardware, &order, Section::Outputs),
            ["a", "c", "b"]
        );
    }

    #[test]
    fn unseen_strips_join_the_end_in_index_order() {
        let filters = Filters::default();
        let mut order = Order::default();
        let before = mixer([sink(1, "a"), sink(2, "b")]);
        drag(&before, &filters, &mut order, Section::Outputs, "a", "b");
        let after = mixer([sink(5, "y"), sink(1, "a"), sink(0, "x"), sink(2, "b")]);
        assert_eq!(
            shown(&after, &filters, &order, Section::Outputs),
            ["b", "a", "x", "y"]
        );
    }

    #[test]
    fn order_follows_devices_to_new_server_indices() {
        let filters = Filters::default();
        let mut order = Order::default();
        let before = mixer([sink(1, "a"), sink(2, "b"), sink(3, "c")]);
        drag(&before, &filters, &mut order, Section::Outputs, "c", "a");
        let restarted = mixer([sink(7, "a"), sink(40, "b"), sink(12, "c")]);
        assert_eq!(
            shown(&restarted, &filters, &order, Section::Outputs),
            ["c", "a", "b"]
        );
    }

    #[test]
    fn streams_of_one_app_move_together_in_index_order() {
        let filters = Filters::default();
        let mut order = Order::default();
        let before = mixer([
            playback(3, "Firefox"),
            playback(5, "mpv"),
            playback(8, "Firefox"),
        ]);
        drag(
            &before,
            &filters,
            &mut order,
            Section::Playback,
            "mpv",
            "Firefox",
        );
        let restarted = mixer([
            playback(20, "Firefox"),
            playback(30, "mpv"),
            playback(11, "Firefox"),
        ]);
        let indices: Vec<u32> = restarted
            .strips(Section::Playback, &filters, &order)
            .into_iter()
            .filter_map(|s| match s {
                Strip::Stream(s) => Some(s.id.index),
                Strip::Device(_) => None,
            })
            .collect();
        assert_eq!(indices, [30, 11, 20]);
    }

    #[test]
    fn strip_hidden_during_a_move_keeps_its_place() {
        let m = mixer([
            sink(1, "a"),
            virtual_sink(2, "hidden"),
            sink(3, "b"),
            sink(4, "c"),
        ]);
        let all = Filters::default();
        let mut hardware = Filters::default();
        hardware.set_device(Direction::Output, DeviceFilter::Hardware);
        let mut order = Order::default();
        drag(&m, &all, &mut order, Section::Outputs, "b", "c");
        drag(&m, &hardware, &mut order, Section::Outputs, "a", "b");
        assert_eq!(
            shown(&m, &all, &order, Section::Outputs),
            ["hidden", "c", "b", "a"]
        );
    }
}
