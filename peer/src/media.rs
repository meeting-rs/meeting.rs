//! Camera, microphone and screen capture.

use gloo_utils::window;
use js_sys::Array;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    DisplayMediaStreamConstraints, MediaDeviceInfo, MediaDeviceKind, MediaDevices, MediaStream,
    MediaStreamConstraints, MediaStreamTrack,
};

#[derive(Clone, Copy)]
pub(crate) enum Source {
    Camera,
    Screen,
}

/// Asks the browser for the local tracks. The user may refuse.
pub(crate) async fn capture(source: Source) -> Result<MediaStream, JsValue> {
    let audio = has_device(MediaDeviceKind::Audioinput).await?;
    match source {
        Source::Camera => {
            let video = has_device(MediaDeviceKind::Videoinput).await?;
            user_media(video, audio).await
        }
        Source::Screen => {
            // Screen first: browsers require it to follow the click closely.
            let stream = display_media().await?;
            if audio {
                for track in tracks(&user_media(false, true).await?) {
                    stream.add_track(&track);
                }
            }
            Ok(stream)
        }
    }
}

pub(crate) fn tracks(stream: &MediaStream) -> Vec<MediaStreamTrack> {
    stream
        .get_tracks()
        .iter()
        .map(|track| track.unchecked_into())
        .collect()
}

async fn user_media(video: bool, audio: bool) -> Result<MediaStream, JsValue> {
    let constraints = MediaStreamConstraints::new();
    constraints.set_video(&JsValue::from_bool(video));
    constraints.set_audio(&JsValue::from_bool(audio));
    let promise = devices()?.get_user_media_with_constraints(&constraints)?;
    Ok(JsFuture::from(promise).await?.unchecked_into())
}

async fn display_media() -> Result<MediaStream, JsValue> {
    let constraints = DisplayMediaStreamConstraints::new();
    constraints.set_audio(&JsValue::from_bool(true));
    let promise = devices()?.get_display_media_with_constraints(&constraints)?;
    Ok(JsFuture::from(promise).await?.unchecked_into())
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
