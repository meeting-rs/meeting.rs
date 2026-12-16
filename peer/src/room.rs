//! The invite link, and what this tab remembers across reloads.

use gloo_utils::window;
use protocol::{ID_LEN, is_valid_id};
use wasm_bindgen::prelude::*;
use web_sys::Storage;

const PEER_KEY: &str = "peer";
const NOTICE_KEY: &str = "notice";

/// Returns the room named by the URL, creating a new one if there is none.
pub(crate) fn current_or_new() -> Result<String, JsValue> {
    let location = window().location();
    let hash = location.hash()?;
    let id = hash.trim_start_matches('#');
    if is_valid_id(id) {
        return Ok(id.to_owned());
    }

    let id = random_id()?;
    // `replaceState` so that "back" does not land on an empty room.
    window()
        .history()?
        .replace_state_with_url(&JsValue::NULL, "", Some(&format!("#{id}")))?;
    Ok(id)
}

/// A fresh room or peer id.
pub(crate) fn random_id() -> Result<String, JsValue> {
    let mut bytes = [0u8; ID_LEN / 2];
    window()
        .crypto()?
        .get_random_values_with_u8_array(&mut bytes)?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Identifies this tab to the server, so that after a reload or a dropped
/// connection it gets its own seat back.
pub(crate) fn peer_id() -> Result<String, JsValue> {
    let storage = storage();
    if let Some(storage) = &storage
        && let Some(id) = storage.get_item(PEER_KEY)?
        && is_valid_id(&id)
    {
        return Ok(id);
    }
    let id = random_id()?;
    if let Some(storage) = &storage {
        storage.set_item(PEER_KEY, &id)?;
    }
    Ok(id)
}

/// Returns to the start page, releasing camera and microphone, and shows
/// `notice` there.
pub(crate) fn leave_with_notice(notice: &str) {
    if let Some(storage) = storage() {
        let _ = storage.set_item(NOTICE_KEY, notice);
    }
    let _ = window().location().reload();
}

/// The notice left by [`leave_with_notice`], once.
pub(crate) fn take_notice() -> Option<String> {
    let storage = storage()?;
    let notice = storage.get_item(NOTICE_KEY).ok()??;
    let _ = storage.remove_item(NOTICE_KEY);
    Some(notice)
}

/// Absent when the browser blocks storage.
fn storage() -> Option<Storage> {
    window().session_storage().ok()?
}
