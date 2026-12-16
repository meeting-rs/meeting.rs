//! Small helpers over the page in `static/index.html`.

use gloo_utils::document;
use wasm_bindgen::prelude::*;
use web_sys::{HtmlElement, HtmlMediaElement, MediaStream};

pub(crate) fn element<T: JsCast>(id: &str) -> T {
    document()
        .get_element_by_id(id)
        .unwrap_or_else(|| panic!("should have #{id} on the page"))
        .dyn_into::<T>()
        .unwrap_or_else(|_| panic!("#{id} has an unexpected element type"))
}

pub(crate) fn set_text(id: &str, text: &str) {
    element::<HtmlElement>(id).set_text_content(Some(text));
}

pub(crate) fn set_hidden(id: &str, hidden: bool) {
    element::<HtmlElement>(id).set_hidden(hidden);
}

pub(crate) fn set_video(id: &str, stream: Option<&MediaStream>) {
    element::<HtmlMediaElement>(id).set_src_object(stream);
}

pub(crate) fn status(text: &str) {
    set_text("status", text);
}
