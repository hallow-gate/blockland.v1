//! Registry of all worlds and sessions. Decides which world a connection joins, enforces caps.
use crate::world::{run_room, Attach, Cmd, Out, RoomTx, World};
use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct RoomKey { pub rift: bool, pub id: u32 }

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode { Surv, Magic }

pub struct Config {
    pub port: u16,
    pub max_rooms: usize,
    pub max_conns: usize,
    pub max_conns_per_ip: usize,
    pub speed: f64,
    pub web_dir: Option<String>,
}
impl Config {
    pub fn from_env() -> Config {
        let g = |k: &str| std::env::var(k).ok();
        let n = |k: &str, d: usize| g(k).and_then(|v| v.parse().ok()).unwrap_or(d);
        let web = g("WEB_DIR").filter(|d| std::path::Path::new(d).join("index.html").exists());
        Config {
            port: g("PORT").and_then(|v| v.parse().ok()).unwrap_or(3000),
            max_rooms: n("MAX_ROOMS", 120),
            max_conns: n("MAX_CONNS", 4000),
            max_conns_per_ip: n("MAX_CONNS_PER_IP", 100),
            speed: g("SPEED").and_then(|v| v.parse().ok()).unwrap_or(1.0),
            web_dir: web,
        }
    }
}

#[derive(Default)]
pub struct Stats {
    pub conns: AtomicUsize,
    pub peak_conns: AtomicUsize,
    pub tick_ns: [AtomicU64; 2],
    pub ticks: [AtomicU64; 2],
    pub max_tick_ns: [AtomicU64; 2],
}
impl Stats {
    pub fn record_tick(&self, rift: bool, ns: u64, steps: u32) {
        let i = rift as usize;
        self.tick_ns[i].fetch_add(ns, Ordering::Relaxed);
        self.ticks[i].fetch_add(steps as u64, Ordering::Relaxed);
        self.max_tick_ns[i].fetch_max(ns / steps.max(1) as u64, Ordering::Relaxed);
    }
}

#[derive(Debug)]
pub enum JoinError { Full }

struct Entry {
    tx: RoomTx,
    count: usize,
    cap: usize,
    mode: Option<Mode>,
    name: Option<String>,
}
#[derive(Clone)]
struct Session { key: RoomKey, pid: u32 }

#[derive(Default)]
struct Inner {
    rooms: BTreeMap<RoomKey, Entry>,
    sessions: HashMap<String, Session>,
    ips: HashMap<String, usize>,
}

pub struct Hub {
    inner: Mutex<Inner>,
    next_pid: AtomicU32,
    next_conn: AtomicU64,
    pub cfg: Config,
    pub stats: Stats,
    pub started: std::time::Instant,
}

pub const MAX_PLAYERS: usize = 20;   // Blockland / Magic Arena players per world
pub const MAX_HUMANS: usize = 10;    // Rift Arena humans per match

impl Hub {
    pub fn new(cfg: Config) -> Arc<Hub> {
        Arc::new(Hub { inner: Mutex::new(Inner::default()), next_pid: AtomicU32::new(1), next_conn: AtomicU64::new(1), cfg, stats: Stats::default(), started: std::time::Instant::now() })
    }
    pub fn next_conn(&self) -> u64 { self.next_conn.fetch_add(1, Ordering::Relaxed) }

    // ---- connection accounting (global cap + per-IP cap) ----
    pub fn conn_open(&self, ip: &str) -> bool {
        let mut g = self.inner.lock().unwrap();
        let total = self.stats.conns.load(Ordering::Relaxed);
        if total >= self.cfg.max_conns { return false; }
        let c = g.ips.entry(ip.to_string()).or_insert(0);
        if self.cfg.max_conns_per_ip > 0 && *c >= self.cfg.max_conns_per_ip { return false; }
        *c += 1;
        let n = self.stats.conns.fetch_add(1, Ordering::Relaxed) + 1;
        self.stats.peak_conns.fetch_max(n, Ordering::Relaxed);
        true
    }
    pub fn conn_close(&self, ip: &str) {
        let mut g = self.inner.lock().unwrap();
        if let Some(c) = g.ips.get_mut(ip) { *c = c.saturating_sub(1); if *c == 0 { g.ips.remove(ip); } }
        self.stats.conns.fetch_sub(1, Ordering::Relaxed);
    }

    // ---- joining ----
    /// Blockland survival / Magic Arena: returns the world's command channel and the player id.
    pub fn attach_blockland(self: &Arc<Self>, sid: Option<&str>, mode: Mode, world: Option<&str>, out: Out, conn: u64) -> Result<(RoomTx, u32), JoinError> {
        let mut g = self.inner.lock().unwrap();
        if let Some(sid) = sid {
            if let Some(s) = g.sessions.get(sid).cloned() {
                if !s.key.rift {
                    if let Some(e) = g.rooms.get(&s.key) {
                        if e.mode == Some(mode) && e.name.as_deref() == world {
                            let tx = e.tx.clone();
                            if tx.send(Cmd::Attach(Attach { pid: s.pid, sid: Some(sid.to_string()), conn, out, resume: true, join: None })).is_ok() { return Ok((tx, s.pid)); }
                            return Err(JoinError::Full);
                        }
                        let _ = e.tx.send(Cmd::Kick { pid: s.pid });   // switched mode / world: drop the old player
                    }
                }
            }
        }
        let key = self.assign(&mut g, false, Some(mode), world)?;
        let pid = self.next_pid.fetch_add(1, Ordering::Relaxed);
        if let Some(sid) = sid { g.sessions.insert(sid.to_string(), Session { key, pid }); }
        let tx = g.rooms.get(&key).unwrap().tx.clone();
        let _ = tx.send(Cmd::Attach(Attach { pid, sid: sid.map(|s| s.to_string()), conn, out, resume: false, join: None }));
        Ok((tx, pid))
    }

    /// Rift Arena: a returning player (same sid) takes over its hero; otherwise None (the client then sends `j`).
    pub fn resume_rift(self: &Arc<Self>, sid: &str, out: Out, conn: u64) -> Option<(RoomTx, u32)> {
        let g = self.inner.lock().unwrap();
        let s = g.sessions.get(sid)?;
        if !s.key.rift { return None; }
        let e = g.rooms.get(&s.key)?;
        let tx = e.tx.clone();
        tx.send(Cmd::Attach(Attach { pid: s.pid, sid: Some(sid.to_string()), conn, out, resume: true, join: None })).ok()?;
        Some((tx, s.pid))
    }

    /// Rift Arena: first `j` message from a connection that is not yet in a match.
    pub fn join_rift(self: &Arc<Self>, sid: Option<&str>, world: Option<&str>, out: Out, conn: u64, name: String, ch: i32) -> Result<(RoomTx, u32), JoinError> {
        let mut g = self.inner.lock().unwrap();
        let key = self.assign(&mut g, true, None, world)?;
        let pid = self.next_pid.fetch_add(1, Ordering::Relaxed);
        if let Some(sid) = sid { g.sessions.insert(sid.to_string(), Session { key, pid }); }
        let tx = g.rooms.get(&key).unwrap().tx.clone();
        let _ = tx.send(Cmd::Attach(Attach { pid, sid: sid.map(|s| s.to_string()), conn, out, resume: false, join: Some((name, ch)) }));
        Ok((tx, pid))
    }

    /// Picks the first world with a free seat (lowest id first, like the Node servers) or creates one.
    /// The seat is reserved immediately so two simultaneous joins can never overfill a world.
    fn assign(self: &Arc<Self>, g: &mut Inner, rift: bool, mode: Option<Mode>, world: Option<&str>) -> Result<RoomKey, JoinError> {
        let cap = if rift { MAX_HUMANS } else { MAX_PLAYERS };
        let found = g.rooms.iter().find(|(k, e)| k.rift == rift && e.mode == mode && e.name.as_deref() == world && e.count < cap).map(|(k, _)| *k);
        if let Some(k) = found { g.rooms.get_mut(&k).unwrap().count += 1; return Ok(k); }
        if g.rooms.len() >= self.cfg.max_rooms { return Err(JoinError::Full); }
        // Blockland worlds (survival + magic) share one id space, Rift matches have their own (as in the Node servers)
        let mut id = 1; while g.rooms.contains_key(&RoomKey { rift, id }) { id += 1; }
        let key = RoomKey { rift, id };
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        g.rooms.insert(key, Entry { tx, count: 1, cap, mode, name: world.map(|s| s.to_string()) });
        let hub = self.clone(); let speed = self.cfg.speed;
        if rift {
            println!("Created rift game {}{}", id, world.map(|w| format!(" ({w})")).unwrap_or_default());
            spawn_world(hub, key, crate::rift::Game::new(id), rx, speed);
        } else {
            println!("Created {} world {}{}", if mode == Some(Mode::Magic) { "magic" } else { "surv" }, id, world.map(|w| format!(" ({w})")).unwrap_or_default());
            spawn_world(hub, key, crate::blockland::BRoom::new(id, mode.unwrap_or(Mode::Surv)), rx, speed);
        }
        Ok(key)
    }

    /// A world tells the hub that a player has been removed for good.
    pub fn released(&self, key: RoomKey, pid: u32, sid: Option<&str>) {
        let mut g = self.inner.lock().unwrap();
        if let Some(e) = g.rooms.get_mut(&key) { e.count = e.count.saturating_sub(1); }
        if let Some(sid) = sid { if g.sessions.get(sid).map(|s| s.pid == pid && s.key == key).unwrap_or(false) { g.sessions.remove(sid); } }
    }

    /// A world asks to be closed because it is empty. Refused when somebody has just reserved a seat.
    pub fn try_close(&self, key: RoomKey) -> bool {
        let mut g = self.inner.lock().unwrap();
        match g.rooms.get(&key) {
            Some(e) if e.count == 0 => { g.rooms.remove(&key); println!("Closed empty {} {}", if key.rift { "rift game" } else { "world" }, key.id); true }
            Some(_) => false,
            None => true,
        }
    }

    fn drop_room(&self, key: RoomKey) {
        let mut g = self.inner.lock().unwrap();
        g.rooms.remove(&key);
        g.sessions.retain(|_, s| s.key != key);
    }

    pub fn summary(&self) -> (usize, usize, usize, usize, usize) {
        let g = self.inner.lock().unwrap();
        let (mut surv, mut magic, mut rift, mut players) = (0, 0, 0, 0);
        for (k, e) in g.rooms.iter() {
            players += e.count;
            if k.rift { rift += 1 } else if e.mode == Some(Mode::Magic) { magic += 1 } else { surv += 1 }
        }
        (g.rooms.len(), surv, magic, rift, players)
    }
}

fn spawn_world<W: World>(hub: Arc<Hub>, key: RoomKey, w: W, rx: tokio::sync::mpsc::UnboundedReceiver<Cmd>, speed: f64) {
    tokio::spawn(async move {
        let h = hub.clone();
        let task = tokio::spawn(run_room(w, rx, h, key, speed));
        if let Err(e) = task.await {
            // The world panicked (a bug). Only this world is lost; every other world keeps running.
            eprintln!("world {:?} crashed: {e}", key);
            hub.drop_room(key);
        }
    });
}
