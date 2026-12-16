//! The web client. All page behaviour lives here.

mod call;
mod dom;
mod media;
mod room;
mod session;

use gloo_events::EventListener;
use gloo_utils::window;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{HtmlButtonElement, HtmlInputElement, MediaStream};

use crate::media::Source;

#[wasm_bindgen(start)]
pub fn main() -> Result<(), JsValue> {
    console_error_panic_hook::set_once();

    let room = room::current_or_new()?;
    let link = window().location().href()?;
    dom::element::<HtmlInputElement>("invite-link").set_value(&link);

    on_click("copy-link", move || {
        let link = link.clone();
        spawn_local(async move {
            let promise = window().navigator().clipboard().write_text(&link);
            if JsFuture::from(promise).await.is_ok() {
                dom::set_text("copy-link", "Copied");
            }
        });
    });
    for (id, source) in [
        ("join-camera", Source::Camera),
        ("join-screen", Source::Screen),
    ] {
        let room = room.clone();
        on_click(id, move || {
            spawn_local(join(room.clone(), source));
        });
    }
    on_click("exit", || {
        // A fresh page without the fragment: new room, media released.
        let location = window().location();
        if let Ok(path) = location.pathname() {
            let _ = location.replace(&path);
        }
    });
    // A different invite link pasted into this tab.
    EventListener::new(&window(), "hashchange", |_| {
        let _ = window().location().reload();
    })
    .forget();

    set_join_enabled(true);
    Ok(())
}

async fn join(room: String, source: Source) {
    set_join_enabled(false);
    dom::set_text("join-error", "");
    let local = match media::capture(source).await {
        Ok(local) if local.get_tracks().length() > 0 => local,
        result => {
            gloo_console::warn!("Capture failed:", result.err().unwrap_or(JsValue::NULL));
            dom::set_text(
                "join-error",
                "Could not access your camera, microphone or screen. Check the permissions and try again.",
            );
            return set_join_enabled(true);
        }
    };

    show_local(&local);
    dom::set_hidden("lobby", true);
    dom::set_hidden("call", false);
    dom::status("Waiting for someone to join…");
    session::run(room, local).await;
}

fn show_local(local: &MediaStream) {
    dom::set_video("local-video", Some(local));
    for (button, kind, label) in [
        ("mute-audio", "audio", "Audio"),
        ("mute-video", "video", "Video"),
    ] {
        let tracks: Vec<_> = media::tracks(local)
            .into_iter()
            .filter(|track| track.kind() == kind)
            .collect();
        dom::element::<HtmlButtonElement>(button).set_disabled(tracks.is_empty());
        let mut muted = false;
        on_click(button, move || {
            muted = !muted;
            for track in &tracks {
                track.set_enabled(!muted);
            }
            let verb = if muted { "Unmute" } else { "Mute" };
            dom::set_text(button, &format!("{verb} {label}"));
        });
    }
}

/// Listens for the life of the page.
fn on_click(id: &str, mut action: impl FnMut() + 'static) {
    EventListener::new(&dom::element::<HtmlButtonElement>(id), "click", move |_| {
        action()
    })
    .forget();
}

fn set_join_enabled(enabled: bool) {
    for id in ["join-camera", "join-screen"] {
        dom::element::<HtmlButtonElement>(id).set_disabled(!enabled);
    }
}
