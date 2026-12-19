//! One connection attempt to the server, from connect to teardown.

use std::rc::Rc;

use libpulse_binding::context::subscribe::InterestMaskSet;
use libpulse_binding::context::{Context, FlagSet, State};
use libpulse_binding::mainloop::standard::Mainloop;
use libpulse_binding::proplist::Proplist;
use libpulse_binding::proplist::properties::{APPLICATION_ID, APPLICATION_NAME};

use super::commands;
use super::feedback::Feedback;
use super::meters::Meters;
use super::state::{Link, SharedRef};
use crate::domain::model::Command;

pub const APP_ID: &str = "darkfader";

pub struct Session {
    context: Context,
    started: bool,
    meters: Meters,
    feedback: Feedback,
}

impl Session {
    pub fn open(mainloop: &Mainloop) -> Option<Session> {
        let props = app_proplist()?;
        let mut context = Context::new_with_proplist(mainloop, APP_ID, &props)?;
        // Autospawn could start a PulseAudio daemon beside a stopped pipewire-pulse.
        context.connect(None, FlagSet::NOAUTOSPAWN, None).ok()?;
        Some(Session {
            context,
            started: false,
            meters: Meters::default(),
            feedback: Feedback::default(),
        })
    }

    pub fn is_ready(&self) -> bool {
        self.started && self.context.get_state() == State::Ready
    }

    pub fn execute(&mut self, command: Command, shared: &SharedRef) {
        if !self.is_ready() {
            return;
        }
        let mut known = shared.borrow_mut();
        let Some(request) = commands::plan(command, &known) else {
            return;
        };
        if let Some(link) = known.link.as_mut() {
            commands::execute(
                request,
                &mut self.context,
                &mut link.introspector,
                &mut self.feedback,
            );
        }
    }

    pub fn update_meters(&mut self, shared: &SharedRef) {
        if !self.is_ready() {
            return;
        }
        if std::mem::take(&mut shared.borrow_mut().meters_dirty) {
            self.meters.reconcile(&mut self.context, shared);
        }
        self.meters.close_connected();
    }

    pub fn update_feedback(&mut self) {
        if self.is_ready() {
            self.feedback.service(&mut self.context);
        }
    }

    pub fn update_routing(&self, shared: &SharedRef) {
        if self.is_ready() {
            shared.borrow_mut().reconcile_routing();
        }
    }

    pub fn is_dead(&self) -> bool {
        matches!(self.context.get_state(), State::Failed | State::Terminated)
    }

    /// Starts mirroring the server once the context is ready.
    pub fn start_if_ready(&mut self, shared: &SharedRef) {
        if self.started || self.context.get_state() != State::Ready {
            return;
        }
        self.started = true;
        let this = Rc::downgrade(shared);
        self.context
            .set_subscribe_callback(Some(Box::new(move |facility, op, index| {
                if let Some(shared) = this.upgrade() {
                    shared.borrow_mut().on_subscription(facility, op, index);
                }
            })));
        self.context.subscribe(
            InterestMaskSet::SINK
                | InterestMaskSet::SOURCE
                | InterestMaskSet::SINK_INPUT
                | InterestMaskSet::SOURCE_OUTPUT
                | InterestMaskSet::CARD
                | InterestMaskSet::MODULE
                | InterestMaskSet::SERVER,
            |_| {},
        );
        let mut restore = self.context.device_restore();
        let this = Rc::downgrade(shared);
        restore.set_subscribe_cb(move |device_type, index| {
            if let Some(shared) = this.upgrade() {
                shared.borrow_mut().on_formats_changed(device_type, index);
            }
        });
        restore.subscribe(true, |_| {});
        shared.borrow_mut().connected(Link {
            introspector: self.context.introspect(),
            restore,
            client: self.context.get_index(),
        });
    }

    pub fn close(mut self, shared: &SharedRef) {
        self.meters = Meters::default();
        self.feedback = Feedback::default();
        // Disconnect before `disconnected()` drops the link, which frees the device-restore
        // callback the context still points to.
        self.context.set_subscribe_callback(None);
        self.context.disconnect();
        shared.borrow_mut().disconnected();
    }
}

pub fn app_proplist() -> Option<Proplist> {
    let mut props = Proplist::new()?;
    props.set_str(APPLICATION_ID, APP_ID).ok()?;
    props.set_str(APPLICATION_NAME, APP_ID).ok()?;
    Some(props)
}
