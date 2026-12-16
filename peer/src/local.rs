//! What this side captures, and the controls that change it.

use std::{cell::RefCell, rc::Rc};

use futures::channel::mpsc::{self, UnboundedReceiver, UnboundedSender};
use gloo_events::EventListener;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{MediaStream, MediaStreamTrack};

use crate::{dom, media};

/// The tracks to send: microphone, picture (screen or camera), screen audio.
pub(crate) type Outgoing = [Option<MediaStreamTrack>; 3];

/// Fires whenever [`Local::outgoing`] has changed.
pub(crate) type Changes = UnboundedReceiver<()>;

#[derive(Clone)]
pub(crate) struct Local {
    state: Rc<RefCell<State>>,
    changed: UnboundedSender<()>,
}

struct State {
    microphone: Option<MediaStreamTrack>,
    camera: Option<MediaStreamTrack>,
    screen: Option<Screen>,
    /// A screen picker is open.
    choosing: bool,
}

struct Screen {
    video: MediaStreamTrack,
    audio: Option<MediaStreamTrack>,
    /// Fires when sharing is stopped from the browser's own controls.
    _ended: EventListener,
}

impl Local {
    pub(crate) fn new(stream: &MediaStream) -> (Local, Changes) {
        let find = |kind: &str| {
            media::tracks(stream)
                .into_iter()
                .find(|track| track.kind() == kind)
        };
        let (changed, changes) = mpsc::unbounded();
        let local = Local {
            state: Rc::new(RefCell::new(State {
                microphone: find("audio"),
                camera: find("video"),
                screen: None,
                choosing: false,
            })),
            changed,
        };
        (local, changes)
    }

    pub(crate) fn outgoing(&self) -> Outgoing {
        let state = self.state.borrow();
        let screen = state.screen.as_ref();
        [
            state.microphone.clone(),
            screen
                .map(|screen| screen.video.clone())
                .or_else(|| state.camera.clone()),
            screen.and_then(|screen| screen.audio.clone()),
        ]
    }

    /// Wires the meeting controls to this media.
    pub(crate) fn bind_controls(&self) {
        let state = self.state.borrow();
        toggle_button("mic", state.microphone.clone(), "Mute", "Unmute");
        toggle_button("camera", state.camera.clone(), "Stop video", "Start video");
        drop(state);

        dom::set_hidden("share", !media::can_share_screen());
        let local = self.clone();
        dom::on_click("share", move || local.toggle_screen());
        self.show_preview();
    }

    fn toggle_screen(&self) {
        if self.state.borrow().screen.is_some() {
            return self.stop_screen();
        }
        if std::mem::replace(&mut self.state.borrow_mut().choosing, true) {
            return;
        }
        // Requested here, not in the task below, to stay within the click.
        let request = media::screen();
        let local = self.clone();
        spawn_local(async move {
            let result = match request {
                Ok(promise) => JsFuture::from(promise).await,
                Err(error) => Err(error),
            };
            local.state.borrow_mut().choosing = false;
            match result {
                Ok(stream) => local.start_screen(stream.unchecked_into()),
                // Usually the user closing the picker.
                Err(error) => gloo_console::log!("Screen not shared:", error),
            }
        });
    }

    fn start_screen(&self, stream: MediaStream) {
        let mut video = None;
        let mut audio = None;
        for track in media::tracks(&stream) {
            match track.kind().as_str() {
                "video" => video = Some(track),
                _ => audio = Some(track),
            }
        }
        let Some(video) = video else { return };
        let local = self.clone();
        let ended = EventListener::once(&video, "ended", move |_| local.stop_screen());
        self.state.borrow_mut().screen = Some(Screen {
            video,
            audio,
            _ended: ended,
        });
        self.screen_changed();
    }

    fn stop_screen(&self) {
        let screen = self.state.borrow_mut().screen.take();
        let Some(screen) = screen else { return };
        screen.video.stop();
        if let Some(audio) = &screen.audio {
            audio.stop();
        }
        self.screen_changed();
    }

    fn screen_changed(&self) {
        let sharing = self.state.borrow().screen.is_some();
        dom::set_attribute("share", "aria-pressed", &sharing.to_string());
        dom::set_text(
            "share-label",
            if sharing {
                "Stop sharing"
            } else {
                "Share screen"
            },
        );
        dom::set_text("self-label", if sharing { "Your screen" } else { "You" });
        dom::toggle_class("self", "sharing", sharing);
        self.show_preview();
        let _ = self.changed.unbounded_send(());
    }

    fn show_preview(&self) {
        let [_, picture, _] = self.outgoing();
        let stream = picture.and_then(|track| {
            let stream = MediaStream::new().ok()?;
            stream.add_track(&track);
            Some(stream)
        });
        dom::set_video("local-video", stream.as_ref());
    }
}

/// A button that switches one track off and on again.
fn toggle_button(
    id: &'static str,
    track: Option<MediaStreamTrack>,
    on: &'static str,
    off: &'static str,
) {
    let Some(track) = track else {
        return dom::set_disabled(id, true);
    };
    dom::on_click(id, move || {
        let muted = track.enabled();
        track.set_enabled(!muted);
        dom::set_attribute(id, "aria-pressed", &muted.to_string());
        dom::set_text(&format!("{id}-label"), if muted { off } else { on });
    });
}
