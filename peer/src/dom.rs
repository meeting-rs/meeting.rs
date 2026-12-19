//! Small helpers over the page in `static/index.html`.

use gloo_events::EventListener;
use gloo_timers::callback::Timeout;
use gloo_utils::document;
use js_sys::Reflect;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{Element, HtmlElement, HtmlInputElement, HtmlMediaElement, MediaStream};

pub(crate) fn element<T: JsCast>(id: &str) -> T {
    document()
        .get_element_by_id(id)
        .unwrap_or_else(|| panic!("should have #{id} on the page"))
        .dyn_into::<T>()
        .unwrap_or_else(|_| panic!("#{id} has an unexpected element type"))
}

/// Listens for the life of the page.
pub(crate) fn on_click(id: &str, mut action: impl FnMut() + 'static) {
    EventListener::new(&element::<Element>(id), "click", move |_| action()).forget();
}

pub(crate) fn set_text(id: &str, text: &str) {
    element::<HtmlElement>(id).set_text_content(Some(text));
}

pub(crate) fn set_hidden(id: &str, hidden: bool) {
    element::<HtmlElement>(id).set_hidden(hidden);
}

pub(crate) fn set_attribute(id: &str, name: &str, value: &str) {
    let _ = element::<Element>(id).set_attribute(name, value);
}

pub(crate) fn set_disabled(id: &str, disabled: bool) {
    let element = element::<Element>(id);
    let _ = element.toggle_attribute_with_force("disabled", disabled);
}

pub(crate) fn toggle_class(id: &str, class: &str, on: bool) {
    let _ = element::<Element>(id)
        .class_list()
        .toggle_with_force(class, on);
}

pub(crate) fn set_media(id: &str, stream: Option<&MediaStream>) {
    element::<HtmlMediaElement>(id).set_src_object(stream);
}

pub(crate) fn status(text: &str) {
    set_text("status", text);
}

pub(crate) fn is_checked(id: &str) -> bool {
    element::<HtmlInputElement>(id).checked()
}

/// A short-lived message about this side's devices.
pub(crate) fn notice(text: &str) {
    set_text("media-error", text);
    Timeout::new(5_000, || set_text("media-error", "")).forget();
}

/// Browsers may refuse to start sound by itself, above all when this side has no
/// camera or microphone open. Then a button asks for the click they want.
pub(crate) fn play_remote() {
    set_hidden("hear", true);
    for id in ["remote-video", "remote-audio", "remote-screen-audio"] {
        let Ok(promise) = element::<HtmlMediaElement>(id).play() else {
            continue;
        };
        spawn_local(async move {
            // Other failures only mean that a newer track replaced the source.
            if let Err(error) = JsFuture::from(promise).await
                && Reflect::get(&error, &"name".into()).is_ok_and(|name| name == "NotAllowedError")
            {
                set_hidden("hear", false);
            }
        });
    }
}
