//! Input injection (§6.8). Positions are in output physical pixels, times in milliseconds.

use smithay::backend::input::{Axis, AxisSource, ButtonState, KeyState, TouchSlot};
use smithay::input::keyboard::FilterResult;
use smithay::input::pointer::{
    AxisFrame, ButtonEvent, CursorImageStatus, MotionEvent, RelativeMotionEvent,
};
use smithay::input::touch::{DownEvent, MotionEvent as TouchMotionEvent, UpEvent};
use smithay::utils::{Logical, Point, SERIAL_COUNTER};
use smithay::wayland::pointer_constraints::{PointerConstraint, with_pointer_constraint};

use crate::Compositor;
use crate::scene::{root_of, surface_under};

/// Where a scroll came from, for `wl_pointer.axis_source`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScrollSource {
    Wheel,
    Finger,
    Continuous,
}

impl Compositor {
    fn to_logical(&self, x: f64, y: f64) -> Point<f64, Logical> {
        (x / self.state.scale, y / self.state.scale).into()
    }

    /// Absolute pointer motion.
    pub fn pointer_motion(&mut self, x: f64, y: f64, time: u32) {
        let Some(pointer) = self.state.seat.get_pointer() else {
            return;
        };
        let mut location = self.to_logical(x, y);
        let previous = pointer.current_location();
        let delta = location - previous;
        // A client that locked the pointer (zwp_locked_pointer_v1) gets only relative motion.
        let locked = pointer.current_focus().is_some_and(|surface| {
            with_pointer_constraint(&surface, &pointer, |c| {
                c.is_some_and(|c| c.is_active() && matches!(&*c, PointerConstraint::Locked(_)))
            })
        });
        if locked {
            location = previous;
        }
        let focus = surface_under(&self.state, location);
        if let Some((surface, _)) = &focus {
            // A constraint made while the pointer was elsewhere takes effect on entering.
            with_pointer_constraint(surface, &pointer, |c| {
                if let Some(c) = c
                    && !c.is_active()
                {
                    c.activate();
                }
            });
        }
        let relative = RelativeMotionEvent {
            delta,
            delta_unaccel: delta,
            utime: time as u64 * 1000,
        };
        let event = MotionEvent {
            location,
            serial: SERIAL_COUNTER.next_serial(),
            time,
        };
        if focus.is_none() && !matches!(self.state.cursor, CursorImageStatus::Named(_)) {
            // Over no client: the host's own arrow, not the last client's cursor.
            self.state.cursor = CursorImageStatus::default_named();
            self.state.cursor_dirty = true;
        }
        pointer.motion(&mut self.state, focus.clone(), &event);
        if delta != (0.0, 0.0).into() {
            pointer.relative_motion(&mut self.state, focus, &relative);
        }
        pointer.frame(&mut self.state);
        let _ = self.flush();
    }

    /// A pointer button (`BTN_LEFT` = 0x110, …). A press focuses the keyboard on the toplevel
    /// under the pointer.
    pub fn pointer_button(&mut self, button: u32, pressed: bool, time: u32) {
        let Some(pointer) = self.state.seat.get_pointer() else {
            return;
        };
        let serial = SERIAL_COUNTER.next_serial();
        if pressed {
            let location = pointer.current_location();
            if let Some((surface, _)) = surface_under(&self.state, location) {
                let root = root_of(&surface);
                if self.state.toplevels.iter().any(|t| *t.wl_surface() == root)
                    && let Some(kbd) = self.state.seat.get_keyboard()
                {
                    kbd.set_focus(&mut self.state, Some(root), serial);
                }
            }
        }
        let event = ButtonEvent {
            serial,
            time,
            button,
            state: if pressed {
                ButtonState::Pressed
            } else {
                ButtonState::Released
            },
        };
        pointer.button(&mut self.state, &event);
        pointer.frame(&mut self.state);
        let _ = self.flush();
    }

    /// Scroll by `(dx, dy)` logical pixels; `v120` carries wheel detents (120 per notch).
    pub fn pointer_axis(
        &mut self,
        dx: f64,
        dy: f64,
        v120: Option<(i32, i32)>,
        source: ScrollSource,
        time: u32,
    ) {
        let Some(pointer) = self.state.seat.get_pointer() else {
            return;
        };
        let source = match source {
            ScrollSource::Wheel => AxisSource::Wheel,
            ScrollSource::Finger => AxisSource::Finger,
            ScrollSource::Continuous => AxisSource::Continuous,
        };
        let mut frame = AxisFrame::new(time).source(source);
        if dx != 0.0 {
            frame = frame.value(Axis::Horizontal, dx);
        }
        if dy != 0.0 {
            frame = frame.value(Axis::Vertical, dy);
        }
        if let Some((h, v)) = v120 {
            if h != 0 {
                frame = frame.v120(Axis::Horizontal, h);
            }
            if v != 0 {
                frame = frame.v120(Axis::Vertical, v);
            }
        }
        if dx == 0.0 && dy == 0.0 && source == AxisSource::Finger {
            // Fingers lifted: the client may start kinetic scrolling.
            frame = frame.stop(Axis::Horizontal).stop(Axis::Vertical);
        }
        pointer.axis(&mut self.state, frame);
        pointer.frame(&mut self.state);
        let _ = self.flush();
    }

    /// A key by Linux evdev code (`KeyEvent.getScanCode()` on Android).
    pub fn key(&mut self, evdev_code: u32, pressed: bool, time: u32) {
        let Some(kbd) = self.state.seat.get_keyboard() else {
            return;
        };
        let state = if pressed {
            KeyState::Pressed
        } else {
            KeyState::Released
        };
        kbd.input::<(), _>(
            &mut self.state,
            (evdev_code + 8).into(),
            state,
            SERIAL_COUNTER.next_serial(),
            time,
            |_, _, _| FilterResult::Forward,
        );
        let _ = self.flush();
    }

    /// A finger touches down. `id` is the Android pointer id.
    pub fn touch_down(&mut self, id: u32, x: f64, y: f64, time: u32) {
        let Some(touch) = self.state.seat.get_touch() else {
            return;
        };
        let location = self.to_logical(x, y);
        let focus = surface_under(&self.state, location);
        let event = DownEvent {
            slot: TouchSlot::from(Some(id)),
            location,
            serial: SERIAL_COUNTER.next_serial(),
            time,
        };
        touch.down(&mut self.state, focus, &event);
    }

    /// A finger moves. Call [`Compositor::touch_frame`] after a batch.
    pub fn touch_motion(&mut self, id: u32, x: f64, y: f64, time: u32) {
        let Some(touch) = self.state.seat.get_touch() else {
            return;
        };
        let location = self.to_logical(x, y);
        let focus = surface_under(&self.state, location);
        let event = TouchMotionEvent {
            slot: TouchSlot::from(Some(id)),
            location,
            time,
        };
        touch.motion(&mut self.state, focus, &event);
    }

    /// A finger lifts.
    pub fn touch_up(&mut self, id: u32, time: u32) {
        let Some(touch) = self.state.seat.get_touch() else {
            return;
        };
        let event = UpEvent {
            slot: TouchSlot::from(Some(id)),
            serial: SERIAL_COUNTER.next_serial(),
            time,
        };
        touch.up(&mut self.state, &event);
    }

    /// Ends a batch of touch events (one Android `MotionEvent`).
    pub fn touch_frame(&mut self) {
        let Some(touch) = self.state.seat.get_touch() else {
            return;
        };
        touch.frame(&mut self.state);
        let _ = self.flush();
    }

    /// The system took the gesture over (e.g. a system back swipe).
    pub fn touch_cancel(&mut self) {
        let Some(touch) = self.state.seat.get_touch() else {
            return;
        };
        touch.cancel(&mut self.state);
        let _ = self.flush();
    }
}
