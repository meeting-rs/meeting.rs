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

#[derive(Clone, Copy, PartialEq)]
enum Device {
    Microphone,
    Camera,
}

impl Device {
    fn button(self) -> &'static str {
        match self {
            Device::Microphone => "mic",
            Device::Camera => "camera",
        }
    }
}

struct State {
    microphone: Option<MediaStreamTrack>,
    camera: Option<MediaStreamTrack>,
    screen: Option<Screen>,
    /// A screen picker is open.
    choosing: bool,
    /// A permission prompt is open, per [`Device`].
    asking: [bool; 2],
}

impl State {
    /// The open track of a device. `None` means the device is not in use.
    fn track(&mut self, device: Device) -> &mut Option<MediaStreamTrack> {
        match device {
            Device::Microphone => &mut self.microphone,
            Device::Camera => &mut self.camera,
        }
    }
}

struct Screen {
    video: MediaStreamTrack,
    audio: Option<MediaStreamTrack>,
    /// Fires when sharing is stopped from the browser's own controls.
    _ended: EventListener,
}

impl Local {
    /// `stream` holds whatever was opted into before joining.
    pub(crate) fn new(stream: Option<&MediaStream>) -> (Local, Changes) {
        let find = |kind: &str| -> Option<MediaStreamTrack> {
            media::tracks(stream?)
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
                asking: [false; 2],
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
        for device in [Device::Microphone, Device::Camera] {
            let local = self.clone();
            dom::on_click(device.button(), move || local.toggle(device));
            self.show_device(device);
        }

        dom::set_hidden("share", !media::can_share_screen());
        let local = self.clone();
        dom::on_click("share", move || local.toggle_screen());
        self.show_preview();
    }

    /// Opens a device, or closes it so that it is really released.
    fn toggle(&self, device: Device) {
        let open = self.state.borrow_mut().track(device).take();
        if let Some(track) = open {
            track.stop();
            return self.device_changed(device);
        }
        if std::mem::replace(&mut self.state.borrow_mut().asking[device as usize], true) {
            return;
        }
        let local = self.clone();
        spawn_local(async move {
            let camera = device == Device::Camera;
            let result = media::capture(camera, !camera).await;
            local.state.borrow_mut().asking[device as usize] = false;
            match result.map(|stream| media::tracks(&stream).into_iter().next()) {
                Ok(Some(track)) => {
                    *local.state.borrow_mut().track(device) = Some(track);
                    local.device_changed(device);
                }
                _ => dom::notice(if camera {
                    "Could not use your camera. Check the permission."
                } else {
                    "Could not use your microphone. Check the permission."
                }),
            }
        });
    }

    fn device_changed(&self, device: Device) {
        self.show_device(device);
        self.show_preview();
        let _ = self.changed.unbounded_send(());
    }

    fn show_device(&self, device: Device) {
        let off = self.state.borrow_mut().track(device).is_none();
        let label = match (device, off) {
            (Device::Microphone, false) => "Mute",
            (Device::Microphone, true) => "Unmute",
            (Device::Camera, false) => "Stop video",
            (Device::Camera, true) => "Start video",
        };
        dom::set_attribute(device.button(), "aria-pressed", &off.to_string());
        dom::set_text(&format!("{}-label", device.button()), label);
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
        dom::toggle_class("self", "off", picture.is_none());
        let stream = picture.and_then(|track| {
            let stream = MediaStream::new().ok()?;
            stream.add_track(&track);
            Some(stream)
        });
        dom::set_media("local-video", stream.as_ref());
    }
}
