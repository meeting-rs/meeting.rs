//! One `RtcPeerConnection`, from `Ready` until the other peer leaves.

use futures::channel::mpsc::UnboundedSender;
use gloo_console::{log, warn};
use js_sys::{Array, Reflect};
use protocol::{IceCandidate, IceServer, Role, Signal};
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{
    MediaStream, RtcConfiguration, RtcIceCandidateInit, RtcIceConnectionState, RtcOfferOptions,
    RtcPeerConnection, RtcPeerConnectionIceEvent, RtcRtpTransceiver, RtcRtpTransceiverDirection,
    RtcSdpType, RtcSessionDescriptionInit, RtcTrackEvent,
};

use crate::{dom, local::Outgoing};

/// Signals on their way to the server, in order.
pub(crate) type Outbox = UnboundedSender<Signal>;

pub(crate) struct Call {
    pc: RtcPeerConnection,
    outgoing: Outgoing,
    outbox: Outbox,
    _on_candidate: Closure<dyn FnMut(RtcPeerConnectionIceEvent)>,
    _on_track: Closure<dyn FnMut(RtcTrackEvent)>,
    _on_state: Closure<dyn FnMut()>,
}

impl Call {
    pub(crate) async fn start(
        role: Role,
        ice_servers: &[IceServer],
        outgoing: Outgoing,
        outbox: Outbox,
    ) -> Result<Call, JsValue> {
        let pc = peer_connection(ice_servers)?;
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

        // Tracks are swapped in and out, so they arrive without a stream. Each
        // gets a player of its own: a video element starts nothing, sound
        // included, until a first frame arrives, and some browsers play only one
        // of the audio tracks given to an element.
        let remote_video = MediaStream::new()?;
        let remote_voice = MediaStream::new()?;
        let remote_screen = MediaStream::new()?;
        let on_track = Closure::<dyn FnMut(_)>::new({
            let pc = pc.clone();
            move |event: RtcTrackEvent| {
                // The third slot of `Outgoing` is the screen's sound.
                let screen = JsValue::from(event.transceiver()) == pc.get_transceivers().get(2);
                let track = event.track();
                let (element, stream) = if track.kind() == "video" {
                    ("remote-video", &remote_video)
                } else if screen {
                    ("remote-screen-audio", &remote_screen)
                } else {
                    ("remote-audio", &remote_voice)
                };
                stream.add_track(&track);
                dom::set_media(element, Some(stream));
                dom::play_remote();
            }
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
            outgoing,
            outbox,
            _on_candidate: on_candidate,
            _on_track: on_track,
            _on_state: on_state,
        };
        if role == Role::Initiator {
            // One slot per entry of `Outgoing`, whether or not it is in use yet,
            // so that sharing a screen never needs a new offer.
            for kind in ["audio", "video", "audio"] {
                call.pc.add_transceiver_with_str(kind);
            }
            call.attach().await?;
            offer(&call.pc, &call.outbox, false).await?;
        }
        call.announce_video();
        Ok(call)
    }

    /// Replaces what this side is sending.
    pub(crate) async fn send(&mut self, outgoing: Outgoing) -> Result<(), JsValue> {
        self.outgoing = outgoing;
        self.attach().await?;
        self.announce_video();
        Ok(())
    }

    fn announce_video(&self) {
        let _ = self
            .outbox
            .unbounded_send(Signal::Video(self.outgoing[1].is_some()));
    }

    /// Puts the outgoing tracks into their slots. The responder has no slots
    /// until the first offer arrives.
    async fn attach(&self) -> Result<(), JsValue> {
        for (transceiver, track) in self.pc.get_transceivers().iter().zip(&self.outgoing) {
            let transceiver: RtcRtpTransceiver = transceiver.unchecked_into();
            transceiver.set_direction(RtcRtpTransceiverDirection::Sendrecv);
            JsFuture::from(transceiver.sender().replace_track(track.as_ref())).await?;
        }
        Ok(())
    }

    /// Applies what the other peer sent.
    pub(crate) async fn receive(&self, signal: Signal) -> Result<(), JsValue> {
        match signal {
            Signal::Offer(sdp) => {
                self.set_remote(RtcSdpType::Offer, &sdp).await?;
                self.attach().await?;
                let answer = JsFuture::from(self.pc.create_answer()).await?;
                let answer = sdp_of(&answer)?;
                set_local(&self.pc, RtcSdpType::Answer, &answer).await?;
                let _ = self.outbox.unbounded_send(Signal::Answer(answer));
            }
            Signal::Video(on) => show_remote_video(on),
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
        dom::set_media("remote-video", None);
        dom::set_media("remote-audio", None);
        dom::set_media("remote-screen-audio", None);
        dom::set_hidden("hear", true);
        show_remote_video(true);
    }
}

/// Covers the guest's picture while there is none, rather than a frozen frame.
fn show_remote_video(on: bool) {
    dom::set_hidden("remote-off", on);
    dom::toggle_class("call", "remote-off", !on);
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
