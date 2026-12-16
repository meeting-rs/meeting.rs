//! One `RtcPeerConnection`, from `Ready` until the other peer leaves.

use futures::channel::mpsc::UnboundedSender;
use gloo_console::{log, warn};
use js_sys::{Array, Reflect};
use protocol::{IceCandidate, IceServer, Role, Signal};
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{
    MediaStream, RtcConfiguration, RtcIceCandidateInit, RtcIceConnectionState, RtcOfferOptions,
    RtcPeerConnection, RtcPeerConnectionIceEvent, RtcSdpType, RtcSessionDescriptionInit,
    RtcTrackEvent,
};

use crate::{dom, media};

/// Signals on their way to the server, in order.
pub(crate) type Outbox = UnboundedSender<Signal>;

pub(crate) struct Call {
    pc: RtcPeerConnection,
    outbox: Outbox,
    _on_candidate: Closure<dyn FnMut(RtcPeerConnectionIceEvent)>,
    _on_track: Closure<dyn FnMut(RtcTrackEvent)>,
    _on_state: Closure<dyn FnMut()>,
}

impl Call {
    pub(crate) async fn start(
        role: Role,
        ice_servers: &[IceServer],
        local: &MediaStream,
        outbox: Outbox,
    ) -> Result<Call, JsValue> {
        let pc = peer_connection(ice_servers)?;
        for track in media::tracks(local) {
            pc.add_track_0(&track, local);
        }

        let on_candidate = Closure::<dyn FnMut(_)>::new({
            let outbox = outbox.clone();
            move |event: RtcPeerConnectionIceEvent| {
                if let Some(candidate) = event.candidate() {
                    let _ = outbox.unbounded_send(Signal::IceCandidate(IceCandidate {
                        candidate: candidate.candidate(),
                        sdp_mid: candidate.sdp_mid(),
                        sdp_m_line_index: candidate.sdp_m_line_index(),
                    }));
                }
            }
        });
        pc.set_onicecandidate(Some(on_candidate.as_ref().unchecked_ref()));

        let on_track = Closure::<dyn FnMut(_)>::new(|event: RtcTrackEvent| {
            let stream: MediaStream = event.streams().get(0).unchecked_into();
            dom::set_video("remote-video", Some(&stream));
        });
        pc.set_ontrack(Some(on_track.as_ref().unchecked_ref()));

        let on_state = Closure::<dyn FnMut()>::new({
            let pc = pc.clone();
            let outbox = outbox.clone();
            move || {
                let state = pc.ice_connection_state();
                log!("ICE state:", state);
                match state {
                    RtcIceConnectionState::Connected => dom::status("Connected."),
                    RtcIceConnectionState::Disconnected => dom::status("Connection interrupted…"),
                    RtcIceConnectionState::Failed => {
                        dom::status("Connection lost. Retrying…");
                        // Only the initiator restarts, so the two never offer at once.
                        if role == Role::Initiator {
                            let (pc, outbox) = (pc.clone(), outbox.clone());
                            spawn_local(async move {
                                if let Err(error) = offer(&pc, &outbox, true).await {
                                    warn!("ICE restart failed:", error);
                                }
                            });
                        }
                    }
                    _ => {}
                }
            }
        });
        pc.set_oniceconnectionstatechange(Some(on_state.as_ref().unchecked_ref()));

        let call = Call {
            pc,
            outbox,
            _on_candidate: on_candidate,
            _on_track: on_track,
            _on_state: on_state,
        };
        if role == Role::Initiator {
            offer(&call.pc, &call.outbox, false).await?;
        }
        Ok(call)
    }

    /// Applies what the other peer sent.
    pub(crate) async fn receive(&self, signal: Signal) -> Result<(), JsValue> {
        match signal {
            Signal::Offer(sdp) => {
                self.set_remote(RtcSdpType::Offer, &sdp).await?;
                let answer = JsFuture::from(self.pc.create_answer()).await?;
                let answer = sdp_of(&answer)?;
                set_local(&self.pc, RtcSdpType::Answer, &answer).await?;
                let _ = self.outbox.unbounded_send(Signal::Answer(answer));
            }
            Signal::Answer(sdp) => self.set_remote(RtcSdpType::Answer, &sdp).await?,
            Signal::IceCandidate(candidate) => {
                let init = RtcIceCandidateInit::new(&candidate.candidate);
                init.set_sdp_mid(candidate.sdp_mid.as_deref());
                init.set_sdp_m_line_index(candidate.sdp_m_line_index);
                let promise = self
                    .pc
                    .add_ice_candidate_with_opt_rtc_ice_candidate_init(Some(&init));
                JsFuture::from(promise).await?;
            }
        }
        Ok(())
    }

    async fn set_remote(&self, kind: RtcSdpType, sdp: &str) -> Result<(), JsValue> {
        let description = RtcSessionDescriptionInit::new(kind);
        description.set_sdp(sdp);
        JsFuture::from(self.pc.set_remote_description(&description)).await?;
        Ok(())
    }
}

impl Drop for Call {
    fn drop(&mut self) {
        // Detach the handlers before their closures are freed.
        self.pc.set_onicecandidate(None);
        self.pc.set_ontrack(None);
        self.pc.set_oniceconnectionstatechange(None);
        self.pc.close();
        dom::set_video("remote-video", None);
    }
}

async fn offer(pc: &RtcPeerConnection, outbox: &Outbox, ice_restart: bool) -> Result<(), JsValue> {
    let options = RtcOfferOptions::new();
    options.set_ice_restart(ice_restart);
    let offer = JsFuture::from(pc.create_offer_with_rtc_offer_options(&options)).await?;
    let sdp = sdp_of(&offer)?;
    set_local(pc, RtcSdpType::Offer, &sdp).await?;
    let _ = outbox.unbounded_send(Signal::Offer(sdp));
    Ok(())
}

async fn set_local(pc: &RtcPeerConnection, kind: RtcSdpType, sdp: &str) -> Result<(), JsValue> {
    let description = RtcSessionDescriptionInit::new(kind);
    description.set_sdp(sdp);
    JsFuture::from(pc.set_local_description(&description)).await?;
    Ok(())
}

fn sdp_of(description: &JsValue) -> Result<String, JsValue> {
    Reflect::get(description, &"sdp".into())?
        .as_string()
        .ok_or_else(|| "session description without SDP".into())
}

fn peer_connection(ice_servers: &[IceServer]) -> Result<RtcPeerConnection, JsValue> {
    let servers: Array = serde_wasm_bindgen::to_value(ice_servers)?.unchecked_into();
    let configuration = RtcConfiguration::new();
    configuration.set_ice_servers(&servers);
    RtcPeerConnection::new_with_configuration(&configuration)
}
