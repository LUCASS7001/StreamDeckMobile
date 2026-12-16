//! One phone session: identity check, pairing, then the press/state loop.

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade};
use axum::extract::{ConnectInfo, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use futures_util::{SinkExt, StreamExt};
use sdm_core::{ClientMsg, PairingState, ServerMsg, PROTOCOL_VERSION};
use sdm_tailscale::{is_tailscale_ip, PeerIdentity};
use tokio::sync::{broadcast, mpsc};

use crate::hub::{Fanout, Hub};

const MAX_FRAME: usize = 64 * 1024;
const HELLO_TIMEOUT: Duration = Duration::from_secs(10);

pub async fn upgrade(
    State(hub): State<Arc<Hub>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> Response {
    let ip = canonical(peer.ip());
    let loopback = ip.is_loopback() && hub.options.allow_loopback;
    if !is_tailscale_ip(ip) && !loopback {
        tracing::warn!(%ip, "refused a connection from outside the tailnet");
        return StatusCode::FORBIDDEN.into_response();
    }
    let origin = headers.get("origin").and_then(|v| v.to_str().ok());
    if !hub.origin_allowed(origin) {
        tracing::warn!(?origin, "refused a WebSocket from a foreign origin");
        return StatusCode::FORBIDDEN.into_response();
    }
    let identity = if loopback {
        PeerIdentity {
            node_id: "local".into(),
            name: "This PC".into(),
            os: std::env::consts::OS.into(),
            user: String::new(),
        }
    } else {
        match hub.identify.identify(ip).await {
            Ok(id) => id,
            Err(e) => {
                tracing::warn!(%ip, error = %e, "could not identify the device");
                return (StatusCode::FORBIDDEN, "Unknown device").into_response();
            }
        }
    };
    ws.max_frame_size(MAX_FRAME).max_message_size(MAX_FRAME).on_upgrade(move |socket| session(hub, socket, identity))
}

pub(crate) fn canonical(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(ip, IpAddr::V4),
        v4 => v4,
    }
}

fn text(msg: &ServerMsg) -> Message {
    Message::Text(msg.to_json().into())
}

async fn session(hub: Arc<Hub>, socket: WebSocket, identity: PeerIdentity) {
    let (mut sink, mut stream) = socket.split();

    // All writes go through one task so the read loop never blocks on a slow phone.
    let (out_tx, mut out_rx) = mpsc::channel::<Message>(64);
    let writer = tokio::spawn(async move {
        while let Some(m) = out_rx.recv().await {
            let closing = matches!(m, Message::Close(_));
            if sink.send(m).await.is_err() || closing {
                break;
            }
        }
        let _ = sink.close().await;
    });
    let send = |m: ServerMsg| {
        let tx = out_tx.clone();
        async move { tx.send(text(&m)).await.is_ok() }
    };

    // 1. hello
    let lang = match tokio::time::timeout(HELLO_TIMEOUT, stream.next()).await {
        Ok(Some(Ok(Message::Text(t)))) => match ClientMsg::from_json(t.as_str()) {
            Ok(ClientMsg::Hello { protocol, lang, .. }) if protocol == PROTOCOL_VERSION => lang,
            Ok(ClientMsg::Hello { protocol, .. }) => {
                send(ServerMsg::Error {
                    code: "protocol".into(),
                    message: format!(
                        "Phone speaks protocol {protocol}, PC speaks {PROTOCOL_VERSION}. Reload the page."
                    ),
                })
                .await;
                drop(out_tx);
                let _ = writer.await;
                return;
            }
            _ => {
                drop(out_tx);
                let _ = writer.await;
                return;
            }
        },
        _ => {
            drop(out_tx);
            let _ = writer.await;
            return;
        }
    };
    send(ServerMsg::Hello {
        protocol: PROTOCOL_VERSION,
        server_version: env!("CARGO_PKG_VERSION").into(),
        device_name: identity.name.clone(),
    })
    .await;

    // 2. pairing
    if !hub.is_approved(&identity.node_id) {
        let mut decision = hub.request_pairing(identity.clone());
        if *decision.borrow() == PairingState::Pending {
            send(ServerMsg::Pairing { state: PairingState::Pending }).await;
        }
        loop {
            if *decision.borrow() != PairingState::Pending {
                break;
            }
            tokio::select! {
                changed = decision.changed() => if changed.is_err() { break },
                incoming = stream.next() => match incoming {
                    Some(Ok(Message::Text(t))) => {
                        if let Ok(ClientMsg::Ping { ts }) = ClientMsg::from_json(t.as_str()) {
                            send(ServerMsg::Pong { ts }).await;
                        }
                    }
                    Some(Ok(_)) => {}
                    _ => {
                        hub.abandon_pairing(&identity.node_id);
                        drop(out_tx);
                        let _ = writer.await;
                        return;
                    }
                },
            }
        }
        let state = *decision.borrow();
        if state != PairingState::Approved {
            send(ServerMsg::Pairing { state: PairingState::Denied }).await;
            drop(out_tx);
            let _ = writer.await;
            return;
        }
        send(ServerMsg::Pairing { state: PairingState::Approved }).await;
    }

    // 3. live session
    hub.client_joined();
    tracing::info!(device = %identity.name, "phone connected");
    hub.refresh_toggles().await;
    let mut fanout = hub.subscribe_fanout();
    let mut meters = hub.subscribe_meters();
    meters.borrow_and_update();
    send(ServerMsg::Snapshot { rev: hub.rev(), deck: hub.deck_view(lang.as_deref()) }).await;
    // Hold keys this phone has down; released if the connection drops mid-hold.
    let mut held: std::collections::HashSet<String> = std::collections::HashSet::new();

    loop {
        tokio::select! {
            incoming = stream.next() => {
                let Some(Ok(msg)) = incoming else { break };
                let Message::Text(t) = msg else {
                    if matches!(msg, Message::Close(_)) { break }
                    continue;
                };
                match ClientMsg::from_json(t.as_str()) {
                    Ok(ClientMsg::Press { req, button }) => {
                        let hub = Arc::clone(&hub);
                        let tx = out_tx.clone();
                        // Presses run concurrently so a slow command never blocks the next key.
                        tokio::spawn(async move {
                            let r = hub.press(&button).await;
                            let msg = ServerMsg::Result { req, ok: r.is_ok(), error: r.err() };
                            let _ = tx.send(text(&msg)).await;
                        });
                    }
                    Ok(ClientMsg::SetMode { mode }) => {
                        if let Err(e) = hub.set_mode(&mode) {
                            send(ServerMsg::Error { code: "mode".into(), message: e.to_string() }).await;
                        }
                    }
                    Ok(ClientMsg::Hold { button, down }) => {
                        if down {
                            held.insert(button.clone());
                        } else {
                            held.remove(&button);
                        }
                        if let Err(e) = hub.hold(&button, down).await {
                            tracing::debug!(error = %e, button, "hold");
                        }
                    }
                    Ok(ClientMsg::Ping { ts }) => { send(ServerMsg::Pong { ts }).await; }
                    Ok(ClientMsg::Hello { .. }) => {}
                    Err(_) => tracing::debug!("ignored an unknown message from the phone"),
                }
            }
            Ok(()) = meters.changed() => {
                let levels = meters.borrow_and_update().as_ref().clone();
                send(ServerMsg::Meters { levels }).await;
            }
            event = fanout.recv() => match event {
                Ok(Fanout::Config) | Err(broadcast::error::RecvError::Lagged(_)) => {
                    send(ServerMsg::Snapshot { rev: hub.rev(), deck: hub.deck_view(lang.as_deref()) }).await;
                }
                Ok(Fanout::State { button, on }) => { send(ServerMsg::State { button, on }).await; }
                Ok(Fanout::Mode { mode, auto }) => { send(ServerMsg::Mode { mode, auto }).await; }
                Ok(Fanout::Live { button, live }) => { send(ServerMsg::Live { button, live }).await; }
                Ok(Fanout::Revoked(node)) if node == identity.node_id => {
                    send(ServerMsg::Pairing { state: PairingState::Denied }).await;
                    let _ = out_tx.send(Message::Close(Some(CloseFrame { code: 4001, reason: "revoked".into() }))).await;
                    break;
                }
                Ok(Fanout::Revoked(_)) => {}
                Err(broadcast::error::RecvError::Closed) => break,
            },
        }
    }

    let still_down: Vec<String> = held.into_iter().collect();
    hub.release_all(&still_down).await;
    hub.client_left();
    tracing::info!(device = %identity.name, "phone disconnected");
    drop(out_tx);
    let _ = writer.await;
}
