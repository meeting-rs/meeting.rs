//! Camera, microphone and screen capture.

use gloo_utils::window;
use js_sys::{Array, Reflect};
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    DisplayMediaStreamConstraints, MediaDeviceInfo, MediaDeviceKind, MediaDevices, MediaStream,
    MediaStreamConstraints, MediaStreamTrack,
};

/// Asks for whichever of camera and microphone exist. The user may refuse.
pub(crate) async fn camera_and_microphone() -> Result<MediaStream, JsValue> {
    let constraints = MediaStreamConstraints::new();
    constraints.set_video(&has_device(MediaDeviceKind::Videoinput).await?.into());
    constraints.set_audio(&has_device(MediaDeviceKind::Audioinput).await?.into());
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

async fn has_device(kind: MediaDeviceKind) -> Result<bool, JsValue> {
    let list = JsFuture::from(devices()?.enumerate_devices()?).await?;
    Ok(Array::from(&list)
        .iter()
        .any(|device| device.unchecked_into::<MediaDeviceInfo>().kind() == kind))
}

fn devices() -> Result<MediaDevices, JsValue> {
    window().navigator().media_devices()
}
