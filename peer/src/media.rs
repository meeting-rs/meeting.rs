//! Camera, microphone and screen capture.

use gloo_utils::window;
use js_sys::Reflect;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    DisplayMediaStreamConstraints, MediaDevices, MediaStream, MediaStreamConstraints,
    MediaStreamTrack,
};

/// Opens the camera, the microphone or both. At least one must be asked for.
/// The user may refuse.
pub(crate) async fn capture(video: bool, audio: bool) -> Result<MediaStream, JsValue> {
    let constraints = MediaStreamConstraints::new();
    constraints.set_video(&video.into());
    constraints.set_audio(&audio.into());
    let promise = devices()?.get_user_media_with_constraints(&constraints)?;
    Ok(JsFuture::from(promise).await?.unchecked_into())
}

/// Must be called straight from a click, as browsers require.
pub(crate) fn screen() -> Result<js_sys::Promise, JsValue> {
    let constraints = DisplayMediaStreamConstraints::new();
    constraints.set_audio(&JsValue::from_bool(true));
    Ok(devices()?
        .get_display_media_with_constraints(&constraints)?
        .unchecked_into())
}

/// Most phones cannot share their screen.
pub(crate) fn can_share_screen() -> bool {
    devices()
        .and_then(|devices| Reflect::has(&devices, &"getDisplayMedia".into()))
        .unwrap_or(false)
}

pub(crate) fn tracks(stream: &MediaStream) -> Vec<MediaStreamTrack> {
    stream
        .get_tracks()
        .iter()
        .map(|track| track.unchecked_into())
        .collect()
}

fn devices() -> Result<MediaDevices, JsValue> {
    window().navigator().media_devices()
}
