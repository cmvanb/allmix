//! Saves sink passthrough formats through module-device-restore.
//!
//! libpulse-binding 2.30's `DeviceRestore::save_formats` passes the address of
//! each wrapper's pointer field instead of the `pa_format_info` pointer, so the
//! request would serialize garbage. This module makes the same call through
//! libpulse-sys on a short-lived private connection, because the binding does
//! not expose its `pa_context` pointer.

use std::collections::BTreeSet;
use std::ffi::{CString, c_void};
use std::ptr;
use std::time::{Duration, Instant};

use libpulse_sys as sys;

use super::convert::pulse_encoding;
use super::session::APP_ID;
use crate::domain::model::Encoding;

const TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveError {
    Setup,
    Connect,
    Timeout,
    /// The server refused the request with this `pa_error_code_t`.
    Rejected(i32),
}

/// Blocks until the server answers, so call it off the mainloop thread.
pub fn save_sink_formats(sink: u32, encodings: &BTreeSet<Encoding>) -> Result<(), SaveError> {
    let deadline = Instant::now() + TIMEOUT;
    let mainloop = Mainloop::new()?;
    let context = mainloop.connect(deadline)?;

    let pcm = sys::pa_encoding_t::PCM;
    let wanted = std::iter::once(pcm).chain(encodings.iter().map(|&e| pulse_encoding(e).into()));
    let formats = wanted.map(Format::new).collect::<Result<Vec<_>, _>>()?;
    let pointers: Vec<*mut sys::pa_format_info> = formats.iter().map(|f| f.0).collect();
    let count = u8::try_from(pointers.len()).map_err(|_| SaveError::Setup)?;

    let mut outcome: Option<bool> = None;
    // SAFETY: the context is ready, every pointer is a live `pa_format_info`, and
    // `outcome` outlives the operation because it is finished or cancelled below.
    let operation = Operation(unsafe {
        sys::pa_ext_device_restore_save_formats(
            context.0,
            sys::PA_DEVICE_TYPE_SINK,
            sink,
            count,
            pointers.as_ptr(),
            Some(record_outcome),
            (&raw mut outcome).cast::<c_void>(),
        )
    });
    if operation.0.is_null() {
        return Err(context.error());
    }
    // SAFETY: the operation pointer stays valid until `Operation` drops.
    while unsafe { sys::pa_operation_get_state(operation.0) } == sys::pa_operation_state_t::Running
    {
        if let Err(e) = mainloop.iterate(deadline) {
            // SAFETY: cancelling stops libpulse from writing to `outcome` later.
            unsafe { sys::pa_operation_cancel(operation.0) };
            return Err(e);
        }
    }
    match outcome {
        Some(true) => Ok(()),
        _ => Err(context.error()),
    }
}

extern "C" fn record_outcome(_: *mut sys::pa_context, success: i32, outcome: *mut c_void) {
    // SAFETY: `outcome` is the `Option<bool>` that `save_sink_formats` keeps alive.
    if let Some(outcome) = unsafe { outcome.cast::<Option<bool>>().as_mut() } {
        *outcome = Some(success != 0);
    }
}

struct Mainloop(*mut sys::pa_mainloop);

impl Mainloop {
    fn new() -> Result<Mainloop, SaveError> {
        // SAFETY: plain constructor; null is handled.
        let raw = unsafe { sys::pa_mainloop_new() };
        if raw.is_null() {
            Err(SaveError::Setup)
        } else {
            Ok(Mainloop(raw))
        }
    }

    fn connect(&self, deadline: Instant) -> Result<Context, SaveError> {
        let name = CString::new(APP_ID).map_err(|_| SaveError::Setup)?;
        // SAFETY: the API vtable belongs to this mainloop, which outlives the
        // context because callers drop the context first.
        let raw = unsafe {
            let api = sys::pa_mainloop_get_api(self.0);
            sys::pa_context_new(api, name.as_ptr())
        };
        if raw.is_null() {
            return Err(SaveError::Setup);
        }
        let context = Context(raw);
        // SAFETY: valid context; null server and spawn API select the defaults.
        let started = unsafe {
            sys::pa_context_connect(raw, ptr::null(), sys::PA_CONTEXT_NOAUTOSPAWN, ptr::null())
        };
        if started < 0 {
            return Err(SaveError::Connect);
        }
        loop {
            // SAFETY: valid context.
            match unsafe { sys::pa_context_get_state(raw) } {
                sys::pa_context_state_t::Ready => return Ok(context),
                sys::pa_context_state_t::Failed | sys::pa_context_state_t::Terminated => {
                    return Err(SaveError::Connect);
                }
                _ => self.iterate(deadline)?,
            }
        }
    }

    fn iterate(&self, deadline: Instant) -> Result<(), SaveError> {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(SaveError::Timeout);
        }
        let timeout_us = i32::try_from(left.as_micros()).unwrap_or(i32::MAX);
        // SAFETY: valid mainloop, driven from this thread only.
        let failed = unsafe {
            sys::pa_mainloop_prepare(self.0, timeout_us) < 0
                || sys::pa_mainloop_poll(self.0) < 0
                || sys::pa_mainloop_dispatch(self.0) < 0
        };
        if failed {
            Err(SaveError::Connect)
        } else {
            Ok(())
        }
    }
}

impl Drop for Mainloop {
    fn drop(&mut self) {
        // SAFETY: owned pointer; the context using it was dropped earlier.
        unsafe { sys::pa_mainloop_free(self.0) };
    }
}

struct Context(*mut sys::pa_context);

impl Context {
    fn error(&self) -> SaveError {
        // SAFETY: valid context.
        SaveError::Rejected(unsafe { sys::pa_context_errno(self.0) })
    }
}

impl Drop for Context {
    fn drop(&mut self) {
        // SAFETY: owned reference.
        unsafe {
            sys::pa_context_disconnect(self.0);
            sys::pa_context_unref(self.0);
        }
    }
}

struct Format(*mut sys::pa_format_info);

impl Format {
    fn new(encoding: sys::pa_encoding_t) -> Result<Format, SaveError> {
        // SAFETY: plain constructor; null is handled before the field write.
        let raw = unsafe { sys::pa_format_info_new() };
        if raw.is_null() {
            return Err(SaveError::Setup);
        }
        // SAFETY: `raw` points to a freshly allocated `pa_format_info`.
        unsafe { (*raw).encoding = encoding };
        Ok(Format(raw))
    }
}

impl Drop for Format {
    fn drop(&mut self) {
        // SAFETY: owned pointer.
        unsafe { sys::pa_format_info_free(self.0) };
    }
}

struct Operation(*mut sys::pa_operation);

impl Drop for Operation {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: owned reference.
            unsafe { sys::pa_operation_unref(self.0) };
        }
    }
}

#[cfg(test)]
mod tests {
    use libpulse_binding::error::Code;

    use super::*;

    #[test]
    #[ignore = "needs a running PulseAudio or pipewire-pulse server"]
    fn server_parses_the_request_and_rejects_an_unknown_sink() {
        let missing = u32::MAX - 1;
        assert_eq!(
            save_sink_formats(missing, &BTreeSet::from([Encoding::Ac3])),
            Err(SaveError::Rejected(Code::NoEntity as i32))
        );
    }
}
