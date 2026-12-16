//! The invite link: the room id lives in the URL fragment.

use gloo_utils::window;
use protocol::{ID_LEN, is_valid_id};
use wasm_bindgen::prelude::*;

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
