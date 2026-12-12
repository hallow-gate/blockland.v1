//! One WebSocket connection: heartbeat, rate limit, JSON parsing, forwarding to the world task.
use crate::hub::{Hub, JoinError, Mode};
use crate::world::{Cmd, Out, RoomTx};
use axum::extract::ws::{Message, Utf8Bytes, WebSocket};
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

pub struct ConnReq {
    pub rift: bool,
    pub sid: Option<String>,
    pub mode: Mode,
    pub world: Option<String>,
    pub ip: String,
}

fn text(s: String) -> Message { Message::Text(Utf8Bytes::from(s)) }

pub async fn serve(socket: WebSocket, hub: Arc<Hub>, req: ConnReq) {
    let (mut sink, mut stream) = socket.split();
    let conn = hub.next_conn();
    let (otx, mut orx) = mpsc::channel::<Utf8Bytes>(256);
    // Our own sender is kept only until a world takes over. After that the world holds the only sender, so when it
    // drops it (player replaced by a newer connection, or removed) `orx` closes and this socket is closed too.
    let mut otx: Option<Out> = Some(otx);
    let mut room: Option<(RoomTx, u32)> = None;
    // token bucket (same numbers as the Node servers): burst + refill per second
    let (cap, refill) = if req.rift { (120.0, 80.0) } else { (80.0, 60.0) };
    let mut tok = cap; let mut lt = Instant::now();

    if req.rift {
        let _ = sink.send(text(crate::rift::defs_msg().to_string())).await;
        if let Some(sid) = req.sid.as_deref() {
            if let Some(r) = hub.resume_rift(sid, otx.clone().unwrap(), conn) { room = Some(r); otx = None; }
        }
    } else {
        match hub.attach_blockland(req.sid.as_deref(), req.mode, req.world.as_deref(), otx.clone().unwrap(), conn) {
            Ok(r) => { room = Some(r); otx = None; }
            Err(JoinError::Full) => { let _ = sink.send(text(json!({"t":"full"}).to_string())).await; let _ = sink.send(Message::Close(None)).await; return; }
        }
    }

    let mut ping = tokio::time::interval(Duration::from_secs(8));
    ping.tick().await;
    let mut alive = true;
    loop {
        tokio::select! {
            incoming = stream.next() => {
                let msg = match incoming { Some(Ok(m)) => m, _ => break };
                alive = true;
                let raw = match msg { Message::Text(t) => t, Message::Close(_) => break, _ => continue };
                let now = Instant::now();
                tok = (tok + now.duration_since(lt).as_secs_f64() * refill).min(cap); lt = now;
                if tok < 1.0 { continue; } tok -= 1.0;
                let v: Value = match serde_json::from_str(raw.as_str()) { Ok(v) => v, Err(_) => continue };
                if !v.is_object() { continue; }
                let t = v.get("t").and_then(|t| t.as_str()).unwrap_or("");
                if req.rift {
                    if t == "pg" { let _ = sink.send(text(json!({"t":"pg","c":v.get("c")}).to_string())).await; continue; }
                    if t == "j" && room.is_none() {
                        if let Some(out) = otx.clone() {
                            let name = crate::util::take_chars(&crate::util::strip_chars(&crate::util::jstr_or(&v, "n", "Player"), &['<', '>', '&']), 16);
                            let name = if name.is_empty() { "Player".to_string() } else { name };
                            let ch = crate::util::ji(&v, "c");
                            match hub.join_rift(req.sid.as_deref(), req.world.as_deref(), out, conn, name, ch) {
                                Ok(r) => { room = Some(r); otx = None; }
                                Err(JoinError::Full) => { let _ = sink.send(text(json!({"t":"full"}).to_string())).await; }
                            }
                        }
                        continue;
                    }
                }
                if let Some((tx, pid)) = &room { if tx.send(Cmd::Msg { pid: *pid, conn, v }).is_err() { break; } }
            }
            out = orx.recv() => {
                match out {
                    Some(b) => { match tokio::time::timeout(Duration::from_secs(10), sink.send(Message::Text(b))).await { Ok(Ok(())) => {}, _ => break } }
                    None => break,   // the world dropped us (replaced by a newer connection / removed)
                }
            }
            _ = ping.tick() => {
                if !alive { break; }
                alive = false;
                if sink.send(Message::Ping(Vec::new().into())).await.is_err() { break; }
            }
        }
    }
    if let Some((tx, pid)) = room { let _ = tx.send(Cmd::Detach { pid, conn }); }
    let _ = sink.close().await;
}
