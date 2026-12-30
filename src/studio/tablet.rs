//! A drawing tablet's pen, or a pen on the screen itself: everywhere it went
//! since the last frame and how hard it was pressed there, for the Brush
//! ([`CanvasInput::trail`]).
//!
//! egui knows a pen as a pointer that says where it is, and no more. How
//! hard it's pressed comes beside that, as the system tells it:
//!
//! - **Windows**: a pen (Windows Ink) is a touch to the window library, so
//!   each place it goes comes as an [`egui::Event::Touch`] with its force,
//!   then as the pointer moved there. A tablet whose driver has Windows Ink
//!   turned off is a mouse, and says nothing of pressure.
//! - **macOS**: a pen is a mouse to the window library, which drops its
//!   pressure. It's read from the same events as AppKit hands them over,
//!   just before the window library sees them ([`mac`]), and put back with
//!   the move each one became.
//!
//! What a pen says of how hard it's pressed is taken as it comes: a
//! tablet's driver, and Windows, have a setting of their own for how firm a
//! hand is.

use crate::canvas_input::CanvasInput;
use eframe::egui::{self, Pos2};
use zigzag::editor::input::Sample;

/// What came with a move of the pointer that a pen made.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Said {
    /// 0 (just touching) to 1.
    pressure: Option<f32>,
    /// It lifted there.
    lifted: bool,
}

/// The press under way, of a pen or of anything else.
#[derive(Default)]
pub struct Tablet {
    down: bool,
    /// The press said how hard it is: it's a pen's.
    pen: bool,
    /// How hard it was pressed where it last was.
    pressed: Option<f32>,
    /// Everywhere the press has been that no drag has been told of yet.
    trail: Vec<Sample>,
}

impl Tablet {
    /// Once a frame, with what the canvas made of it: `input`'s trail, if a
    /// pen that says how hard it's pressed is what's dragging. (A mouse has
    /// none: there's where it is, as ever.)
    pub fn frame(&mut self, ctx: &egui::Context, input: &mut CanvasInput) {
        #[cfg(target_os = "macos")]
        let zoom = ctx.zoom_factor();
        // What a stroke that ended this frame went through, apart from one
        // begun right after it.
        let mut ended = None;
        ctx.input(|i| {
            let mut touch: Option<(Pos2, Said)> = None;
            for e in &i.events {
                match *e {
                    egui::Event::Touch { phase, pos, force, .. } => {
                        let lifted = matches!(phase, egui::TouchPhase::End | egui::TouchPhase::Cancel);
                        touch = Some((pos, Said { pressure: force, lifted }));
                    }
                    egui::Event::PointerMoved(at) => {
                        // (Of two fingers, only the first is the pointer.)
                        let said = touch.take().filter(|t| t.0 == at).map(|t| t.1);
                        #[cfg(target_os = "macos")]
                        let said = said.or_else(|| mac::said(at * zoom));
                        self.moved(at, said);
                    }
                    egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, .. } => {
                        if pressed {
                            self.press(pos);
                        } else if self.down {
                            ended = Some((self.pen, std::mem::take(&mut self.trail)));
                            self.down = false;
                        }
                    }
                    egui::Event::PointerGone | egui::Event::WindowFocused(false) => {
                        self.down = false;
                        self.trail.clear();
                    }
                    _ => {}
                }
            }
        });
        if input.drag_stopped {
            if let Some((true, trail)) = ended {
                input.trail = trail;
            }
        } else if input.dragged {
            let trail = std::mem::take(&mut self.trail);
            if self.pen {
                input.trail = trail;
            }
        }
        // (A press on something else, or one that can't become a drag any
        // more, has none to tell.)
        if !input.down_on || input.long_touched {
            self.trail.clear();
        }
    }

    fn moved(&mut self, at: Pos2, said: Option<Said>) {
        self.pressed = match said {
            // (As it lifts it isn't pressed any more: that says nothing of
            // the line, which ends as it was.)
            Some(Said { lifted: true, .. }) => self.pressed,
            // (One that has said so and now says nothing barely touches.)
            Some(Said { pressure, .. }) => {
                pressure.filter(|p| p.is_finite()).map(|p| p.clamp(0.0, 1.0)).or((self.down && self.pen).then_some(0.0))
            }
            None => None,
        };
        if self.down {
            self.pen |= self.pressed.is_some();
            self.trail.push(Sample { at, pressure: self.pressed, id: None });
        }
    }

    fn press(&mut self, at: Pos2) {
        self.down = true;
        self.pen = self.pressed.is_some();
        self.trail.clear();
        self.trail.push(Sample { at, pressure: self.pressed, id: None });
    }
}

impl crate::app::Studio {
    /// A pen that says how hard it's pressed has painted: the Brush offers
    /// Pressure from then on, also the next time ZigZag opens.
    pub(crate) fn keep_pen(&mut self) {
        if self.ws.brush.pen && !self.prefs.pen_pressure {
            self.prefs.pen_pressure = true;
            self.prefs.save();
        }
    }
}

/// Hear how hard a pen is pressed, from here on (macOS: see [`mac`]).
/// Called on the main thread as the window opens.
pub fn listen() {
    #[cfg(target_os = "macos")]
    mac::listen();
}

#[cfg(target_os = "macos")]
mod mac {
    //! A monitor of the app's own events, which AppKit calls with each one
    //! before it goes to the window. A mouse event whose subtype is a tablet
    //! point comes from a pen, and says how hard it's pressed. (What a
    //! trackpad says of how hard it's pressed isn't that: it has another
    //! subtype.)

    use super::Said;
    use block2::RcBlock;
    use eframe::egui::Pos2;
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSEvent, NSEventMask, NSEventSubtype, NSEventType};
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::ptr::NonNull;

    /// Kept at most: some minutes' worth, should no canvas ask for them.
    const KEPT: usize = 8192;
    /// The same place, in points: the window library's own sums, done over.
    const SAME: f32 = 0.05;

    thread_local! {
        /// What pens said, with where (points from the window's top left),
        /// until the move each became is read.
        static HEARD: RefCell<VecDeque<(Pos2, Said)>> = const { RefCell::new(VecDeque::new()) };
    }

    pub fn listen() {
        if MainThreadMarker::new().is_none() {
            return;
        }
        let handler = RcBlock::new(|event: NonNull<NSEvent>| -> *mut NSEvent {
            // SAFETY: the event AppKit is about to dispatch, which it keeps
            // while this runs.
            hear(unsafe { event.as_ref() });
            event.as_ptr()
        });
        let mask = NSEventMask::LeftMouseDown | NSEventMask::LeftMouseDragged | NSEventMask::LeftMouseUp;
        // SAFETY: it returns the event it was given. AppKit copies the block.
        let monitor = unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(mask, &handler) };
        // (It listens for as long as the app is open.)
        std::mem::forget(monitor);
    }

    /// (Only presses, drags and lifts come here, which have a subtype.)
    fn hear(event: &NSEvent) {
        let kind = event.r#type();
        let pen = event.subtype() == NSEventSubtype::TabletPoint;
        // Every place a pen goes, not the last of each few: a quick stroke's
        // width is in them. (A mouse's stay as the system hands them over.)
        if kind == NSEventType::LeftMouseDown {
            NSEvent::setMouseCoalescingEnabled(!pen);
        }
        if pen && let Some(at) = place(event) {
            let lifted = kind == NSEventType::LeftMouseUp;
            keep(at, Said { pressure: Some(event.pressure()), lifted });
            if lifted {
                NSEvent::setMouseCoalescingEnabled(true);
            }
        }
    }

    /// Where it is in its window, as the window library works it out.
    fn place(event: &NSEvent) -> Option<Pos2> {
        let window = event.window(MainThreadMarker::new()?)?;
        let at = window.contentView()?.convertPoint_fromView(event.locationInWindow(), None);
        Some(Pos2::new(at.x as f32, at.y as f32))
    }

    pub(super) fn keep(at: Pos2, said: Said) {
        HEARD.with_borrow_mut(|heard| {
            if heard.len() >= KEPT {
                heard.pop_front();
            }
            heard.push_back((at, said));
        });
    }

    /// What a pen said as the pointer moved to `at` (points from the
    /// window's top left), if a pen moved it there. What it said before then
    /// is done with.
    pub(super) fn said(at: Pos2) -> Option<Said> {
        HEARD.with_borrow_mut(|heard| {
            let k = heard.iter().position(|(p, _)| p.distance(at) < SAME)?;
            heard.drain(..=k).last().map(|(_, said)| said)
        })
    }
}

#[cfg(test)]
mod tests;
