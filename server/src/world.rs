//! A "world" is one room / match. Every world runs as its own tokio task that owns its state exclusively
//! (actor model): no locks inside the simulation, worlds run in parallel on multi-core hosts, and a bug in one
//! world can never corrupt or stall another.
use crate::hub::{Hub, RoomKey};
use axum::extract::ws::Utf8Bytes;
use serde_json::Value;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

/// Outgoing queue of one connection. Bounded: a client that cannot keep up gets messages dropped
/// instead of growing server memory (and is disconnected by the heartbeat if it is really gone).
pub type Out = mpsc::Sender<Utf8Bytes>;
pub type RoomTx = mpsc::UnboundedSender<Cmd>;

pub struct Attach {
    pub pid: u32,
    pub sid: Option<String>,
    pub conn: u64,
    pub out: Out,
    /// true: take over an existing (disconnected) player of this session
    pub resume: bool,
    /// Rift Arena: the player picked a name/champion and wants a hero
    pub join: Option<(String, i32)>,
}

pub enum Cmd {
    Attach(Attach),
    Msg { pid: u32, conn: u64, v: Value },
    Detach { pid: u32, conn: u64 },
    /// remove a player right now (mode switch)
    Kick { pid: u32 },
    Close,
}

pub trait World: Send + 'static {
    fn attach(&mut self, a: Attach, hub: &Hub, key: RoomKey);
    fn message(&mut self, pid: u32, conn: u64, m: Value);
    fn detach(&mut self, pid: u32, conn: u64);
    fn kick(&mut self, pid: u32, hub: &Hub, key: RoomKey);
    /// one fixed simulation step (seconds)
    fn step(&mut self, dt: f64, hub: &Hub, key: RoomKey);
    fn broadcast(&mut self);
    /// true when this world is empty and may be closed (the hub still has the final say)
    fn want_close(&mut self, dt: f64) -> bool;
}

pub const DT: f64 = 0.05;
const WAKE_MS: u64 = 25;

pub async fn run_room<W: World>(mut w: W, mut rx: mpsc::UnboundedReceiver<Cmd>, hub: Arc<Hub>, key: RoomKey, speed: f64) {
    let mut iv = tokio::time::interval(Duration::from_millis(WAKE_MS));
    iv.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut last = Instant::now();
    let mut acc = 0.0f64;
    let mut tk: u64 = 0;
    loop {
        tokio::select! {
            cmd = rx.recv() => match cmd {
                None | Some(Cmd::Close) => break,
                Some(Cmd::Attach(a)) => w.attach(a, &hub, key),
                Some(Cmd::Msg { pid, conn, v }) => w.message(pid, conn, v),
                Some(Cmd::Detach { pid, conn }) => w.detach(pid, conn),
                Some(Cmd::Kick { pid }) => w.kick(pid, &hub, key),
            },
            _ = iv.tick() => {
                let now = Instant::now();
                // Fixed 20 Hz simulation that catches up after a late wake-up (shared / throttled CPU on free hosts)
                acc = (acc + now.duration_since(last).as_secs_f64()).min(0.4);
                last = now;
                let t0 = Instant::now();
                let mut steps = 0;
                while acc >= DT - 0.001 && steps < 4 {
                    acc -= DT; steps += 1; tk += 1;
                    w.step(DT * speed, &hub, key);
                    if tk % 2 == 0 && (acc < DT - 0.001 || steps >= 4) { w.broadcast(); }
                }
                if steps > 0 { hub.stats.record_tick(key.rift, t0.elapsed().as_nanos() as u64, steps); }
                if w.want_close(WAKE_MS as f64 / 1000.0) && hub.try_close(key) { break; }
            }
        }
    }
}
