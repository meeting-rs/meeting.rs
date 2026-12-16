//! Small helpers over the page in `static/index.html`.

use gloo_events::EventListener;
use gloo_utils::document;
use wasm_bindgen::prelude::*;
use web_sys::{Element, HtmlElement, HtmlMediaElement, MediaStream};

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

pub(crate) fn set_video(id: &str, stream: Option<&MediaStream>) {
    element::<HtmlMediaElement>(id).set_src_object(stream);
}

pub(crate) fn status(text: &str) {
    set_text("status", text);
}
