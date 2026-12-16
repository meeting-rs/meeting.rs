//! The web client. All page behaviour lives here.

mod call;
mod dom;
mod local;
mod media;
mod room;
mod session;

use gloo_events::EventListener;
use gloo_timers::callback::Timeout;
use gloo_utils::window;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::HtmlInputElement;

use crate::local::Local;

#[wasm_bindgen(start)]
pub fn main() -> Result<(), JsValue> {
    console_error_panic_hook::set_once();

    let room = room::current_or_new()?;
    let link = window().location().href()?;
    dom::element::<HtmlInputElement>("invite-link").set_value(&link);

    for (button, label, text) in [
        ("copy-link", "copy-link", "Copy"),
        ("copy-link-call", "copy-link-call", "Copy invite link"),
        ("invite", "invite-label", "Invite"),
    ] {
        copy_on_click(button, label, text, link.clone());
    }
    dom::on_click("join", move || spawn_local(join(room.clone())));
    for (id, minimized) in [("minimize", true), ("restore", false)] {
        dom::on_click(id, move || {
            dom::toggle_class("self", "minimized", minimized);
            dom::set_hidden("restore", !minimized);
        });
    }
    // Back to the lobby of the same room, with camera and microphone released.
    dom::on_click("leave", || {
        let _ = window().location().reload();
    });
    // A different invite link pasted into this tab.
    EventListener::new(&window(), "hashchange", |_| {
        let _ = window().location().reload();
    })
    .forget();

    if let Some(notice) = room::take_notice() {
        dom::set_text("join-error", &notice);
    }
    dom::set_disabled("join", false);
    Ok(())
}

async fn join(room: String) {
    dom::set_disabled("join", true);
    dom::set_text("join-error", "");
    let stream = match media::camera_and_microphone().await {
        Ok(stream) if stream.get_tracks().length() > 0 => stream,
        result => {
            gloo_console::warn!("Capture failed:", result.err().unwrap_or(JsValue::NULL));
            dom::set_text(
                "join-error",
                "Could not use your camera or microphone. Check the permissions and try again.",
            );
            return dom::set_disabled("join", false);
        }
    };

    let (local, changes) = Local::new(&stream);
    local.bind_controls();
    dom::set_hidden("lobby", true);
    dom::set_hidden("call", false);
    session::run(room, local, changes).await;
}

/// Copies the invite link and says so on the button for a moment.
fn copy_on_click(button: &str, label: &'static str, text: &'static str, link: String) {
    dom::on_click(button, move || {
        let link = link.clone();
        spawn_local(async move {
            let promise = window().navigator().clipboard().write_text(&link);
            let done = JsFuture::from(promise).await.is_ok();
            dom::set_text(label, if done { "Copied" } else { "Copy failed" });
            Timeout::new(2_000, move || dom::set_text(label, text)).forget();
        });
    });
}
