//! Port of server.js: Blockland night-survival worlds and Magic Arena (spells, potions, PvP).
//! One `BRoom` = one world (max 20 players). Same JSON protocol as the Node version.
use crate::hub::{Hub, Mode, RoomKey, MAX_PLAYERS};
use crate::util::*;
use crate::world::{Attach, Out, World};
use axum::extract::ws::Utf8Bytes;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

const GRACE: Duration = Duration::from_millis(12_000);
const ZC: [f64; 2] = [0.0, -7.0];
const ZR: f64 = 9.0;
fn day_len(r: i32) -> f64 { (80.0 - r as f64 * 4.0).max(35.0) }
fn night_len(r: i32) -> f64 { 40.0 + r as f64 * 4.0 }

// ---------------------------------------------------------------- static data
#[derive(Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
enum Sk { Proj, Beam, Trap, Zone, Blink, Shield, Torn, Bh }

#[derive(Deserialize, Clone, Debug)]
#[serde(default)]
struct Spell {
    n: String, k: Sk, cost: f64, cd: f64, v: f64, dmg: f64, splash: f64, life: f64, r: f64, delay: f64, len: f64, w: f64,
    slow: f64, range: f64, arm: f64, rad: f64, root: f64, n3: f64, spread: f64, dist: f64, abs: f64, dur: f64, kb: f64,
    twirl: f64, core: f64, fade: f64, #[serde(rename = "dEdge")] d_edge: f64, #[serde(rename = "dCore")] d_core: f64, lock: f64,
}
impl Default for Spell { fn default() -> Self { Spell { n: String::new(), k: Sk::Proj, cost: 0.0, cd: 0.0, v: 0.0, dmg: 0.0, splash: 0.0, life: 0.0, r: 0.0, delay: 0.0, len: 0.0, w: 0.0, slow: 0.0, range: 0.0, arm: 0.0, rad: 0.0, root: 0.0, n3: 0.0, spread: 0.0, dist: 0.0, abs: 0.0, dur: 0.0, kb: 0.0, twirl: 0.0, core: 0.0, fade: 0.0, d_edge: 0.0, d_core: 0.0, lock: 0.0 } } }

#[derive(Deserialize)]
struct RawData { #[serde(rename = "SP")] sp: Vec<Spell> }

#[derive(Clone, Copy)]
pub struct Obs { pub x: f64, pub z: f64, pub r: f64, pub h: f64, pub k: u8 }

struct Data { sp: Vec<Spell>, surv_obs: Vec<Obs>, obs: Vec<Obs>, deco: Value }
static DATA: OnceLock<Data> = OnceLock::new();
fn data() -> &'static Data { DATA.get_or_init(build_data) }

/// Terrain height. Identical to the client's function.
pub fn th(x: f64, z: f64) -> f64 {
    let d = x.hypot(z);
    let hill = (x * 0.03).sin() * 6.0 + (z * 0.035).cos() * 6.0 + ((x + z) * 0.07).sin() * 3.0 + (x * 0.13).sin() * (z * 0.11).cos() * 1.2 + ((x * 0.012 + 1.0).sin() * (z * 0.014).cos()).max(0.0) * 14.0;
    let m = ((d - 12.0) / 30.0).max(0.0).min(1.0);
    hill * m + 1.5 + if d > 170.0 { -(d - 170.0) * 0.4 } else { 0.0 }
}

fn gen(n: usize, min_h: f64, min_d: f64, range: f64) -> Vec<[f64; 2]> {
    let mut a = Vec::with_capacity(n);
    while a.len() < n {
        let x = (rnd01() - 0.5) * range; let z = (rnd01() - 0.5) * range;
        if th(x, z) < min_h || x.hypot(z) < min_d || x.hypot(z) > 175.0 { continue; }
        a.push([fix(x, 1), fix(z, 1)]);
    }
    a
}

pub fn surv_obstacles() -> Vec<Obs> {
    // The client generates trees/rocks with this seeded generator; the server must reproduce it exactly (same seed, same call order).
    let mut o = Vec::new(); let mut seed: i64 = 7;
    let mut rn = || { seed = (seed * 16807) % 2147483647; seed as f64 / 2147483647.0 };
    for _ in 0..260 {
        let x = (rn() - 0.5) * 340.0; let z = (rn() - 0.5) * 340.0; let h = th(x, z);
        if x.hypot(z) < 14.0 || h < 1.0 || h > 10.0 { continue; }
        let s = 0.8 + rn() * 0.8; o.push(Obs { x, z, r: 0.95 * s, h: 7.5 * s, k: b't' });
    }
    for _ in 0..80 {
        let x = (rn() - 0.5) * 340.0; let z = (rn() - 0.5) * 340.0; let h = th(x, z);
        if x.hypot(z) < 14.0 || h < 0.5 { continue; }
        let s = 0.6 + rn() * 1.6; rn(); o.push(Obs { x, z, r: 1.1 * s, h: 1.6 * s + 0.3, k: b'w' });
    }
    o
}

fn build_data() -> Data {
    let raw: RawData = serde_json::from_str(include_str!("../data/blockland.json")).expect("blockland.json");
    let mut sp = raw.sp;
    if let Some(v) = std::env::var("BH_LOCK_S").ok().and_then(|v| v.parse::<f64>().ok()) { if let Some(s) = sp.get_mut(11) { s.lock = v; } }
    let surv_obs = surv_obstacles();
    // Magic Arena scenery: generated once per server process and sent to every client, so everybody sees the same walls.
    let (mut cr, mut pl, mut ar, mut wm, mut isl): (Vec<Value>, Vec<Value>, Vec<Value>, Vec<Value>, Vec<Value>) = Default::default();
    let mut ob: Vec<Obs> = Vec::new();
    let spot = |a: f64, b: f64, c: f64| -> [f64; 2] { loop { let x = (rnd01() - 0.5) * 340.0; let z = (rnd01() - 0.5) * 340.0; let d = x.hypot(z); if d < a || d > b || th(x, z) < c { continue; } return [fix(x, 1), fix(z, 1)]; } };
    for _ in 0..40 { let [x, z] = spot(18.0, 175.0, 0.8); cr.push(json!([x, z])); ob.push(Obs { x, z, r: 1.7, h: 4.5, k: b'c' }); }
    for i in 0..14 {
        let a = i as f64 / 14.0 * 6.283; let x = fix(a.cos() * 30.0, 1); let z = fix(a.sin() * 30.0 - 7.0, 1); let hh = if i % 3 != 0 { 8.0 } else { 4.5 };
        pl.push(json!([x, z, hh])); ob.push(Obs { x, z, r: 1.2, h: hh + 1.0, k: b'w' });
    }
    for _ in 0..14 { let [x, z] = spot(40.0, 170.0, 1.0); let hh = fix(4.0 + rnd01() * 5.0, 1); pl.push(json!([x, z, hh])); ob.push(Obs { x, z, r: 1.2, h: hh + 1.0, k: b'w' }); }
    for _ in 0..4 {
        let [x, z] = spot(60.0, 120.0, 1.5); let ang = (-x).atan2(-z); ar.push(json!([x, z]));
        for s in [-1.0f64, 1.0] { ob.push(Obs { x: x + s * 4.0 * ang.cos(), z: z - s * 4.0 * ang.sin(), r: 1.2, h: 10.5, k: b'w' }); }
    }
    for _ in 0..3 { let [x, z] = spot(35.0, 150.0, 2.0); wm.push(json!([x, z, fix(rnd01() * 6.0, 2)])); ob.push(Obs { x, z, r: 3.2, h: 12.5, k: b'w' }); }
    for _ in 0..6 { let [x, z] = spot(30.0, 160.0, 1.0); let r = fix(6.0 + rnd01() * 5.0, 1); isl.push(json!([x, z, r, fix(th(x, z) + 26.0 + rnd01() * 22.0, 1)])); }
    ob.push(Obs { x: 0.0, z: 0.0, r: 5.6, h: 8.0, k: b'f' });
    let mut all = surv_obs.clone(); all.extend(ob);
    Data { sp, surv_obs, obs: all, deco: json!({"cr": cr, "pl": pl, "ar": ar, "wm": wm, "isl": isl}) }
}

fn clear_of(x: f64, z: f64, m: f64) -> bool { !data().obs.iter().any(|o| (x - o.x).hypot(z - o.z) < o.r + m) }
fn free_spot(min_h: f64, min_d: f64, range: f64, m: f64) -> [f64; 2] {
    for _ in 0..300 { let q = gen(1, min_h, min_d, range)[0]; if clear_of(q[0], q[1], m) { return q; } }
    gen(1, min_h, min_d, range)[0]
}

fn seg_dist(a: [f64; 3], b: [f64; 3], p: [f64; 3]) -> f64 {
    let (vx, vy, vz) = (b[0] - a[0], b[1] - a[1], b[2] - a[2]); let l2 = vx * vx + vy * vy + vz * vz;
    let t = if l2 > 0.0 { (((p[0] - a[0]) * vx + (p[1] - a[1]) * vy + (p[2] - a[2]) * vz) / l2).max(0.0).min(1.0) } else { 0.0 };
    hyp3(a[0] + vx * t - p[0], a[1] + vy * t - p[1], a[2] + vz * t - p[2])
}

// ---------------------------------------------------------------- entities
#[derive(Clone, Copy)] struct Pj { id: u32, s: usize, o: u32, x: f64, y: f64, z: f64, dx: f64, dy: f64, dz: f64, life: f64 }
#[derive(Clone, Copy)] struct Bm { id: u32, s: usize, o: u32, x: f64, y: f64, z: f64, dx: f64, dy: f64, dz: f64, t: f64 }
#[derive(Clone, Copy)] struct Zn { id: u32, s: usize, o: u32, x: f64, z: f64, t: f64 }
#[derive(Clone, Copy)] struct Tn { id: u32, o: u32, x: f64, z: f64, dx: f64, dz: f64, run: f64, st: i32, vic: u32, t: f64 }
#[derive(Clone, Copy)] struct Bh { id: u32, o: u32, x: f64, z: f64, age: f64 }
#[derive(Clone, Copy)] struct Tr { id: u32, o: u32, x: f64, z: f64, y: f64, arm: f64, life: f64 }
#[derive(Clone, Copy)] struct Pot { x: f64, z: f64, k: u8, on: bool, t: f64 }
#[derive(Clone, Copy)] struct Mon { id: u32, x: f64, z: f64, spd: f64 }

struct P {
    id: u32, sid: Option<String>, out: Option<Out>, conn: u64, n: String, c: i32,
    x: f64, y: f64, z: f64, r: f64, m: i32, dead: bool, joined: bool, tg: u32, sp: i32,
    hp: f64, mana: f64, sh: f64, sh_t: f64, slow: f64, root: f64, burn: f64, burn_by: u32, inv: f64, tw: f64, tw_i: f64,
    bh_a: f64, bh_by: u32, bh_f: f64, bag_l: i32, bag_m: i32, cd: [f64; 12], k: i32, d: i32, streak: i32, resp_t: f64,
    bu: bool, lc: f64, leave_at: Option<Instant>,
}
impl P {
    fn new(id: u32, sid: Option<String>, out: Out, conn: u64) -> P {
        let mut cd = [0.0; 12]; cd[11] = now_ms() + data().sp[11].lock * 1000.0;
        P { id, sid, out: Some(out), conn, n: "Player".into(), c: 0, x: 0.0, y: 1.5, z: 0.0, r: 0.0, m: 0, dead: false, joined: false, tg: 0, sp: 0,
            hp: 100.0, mana: 100.0, sh: 0.0, sh_t: 0.0, slow: 0.0, root: 0.0, burn: 0.0, burn_by: 0, inv: 0.0, tw: 0.0, tw_i: 0.0,
            bh_a: 0.0, bh_by: 0, bh_f: 0.0, bag_l: 1, bag_m: 1, cd, k: 0, d: 0, streak: 0, resp_t: 0.0, bu: false, lc: 0.0, leave_at: None }
    }
    fn on(&self) -> bool { self.out.is_some() }
    fn live(&self) -> bool { self.joined && !self.dead && self.on() }
    fn tx(&self, s: &Utf8Bytes) { if let Some(o) = &self.out { let _ = o.try_send(s.clone()); } }
}
fn utf(v: &Value) -> Utf8Bytes { Utf8Bytes::from(v.to_string()) }

#[derive(Clone, Copy, PartialEq)] enum Fs { On, Warn, Out }
impl Fs { fn s(self) -> &'static str { match self { Fs::On => "on", Fs::Warn => "warn", Fs::Out => "out" } } }

pub struct BRoom {
    id: u32, mode: Mode, players: Vec<P>,
    // magic
    born: f64, t: f64, nid: u32, pj: Vec<Pj>, bm: Vec<Bm>, zn: Vec<Zn>, tn: Vec<Tn>, bh: Vec<Bh>, tr: Vec<Tr>,
    sb: Vec<Value>, sb_t: f64, pots: Vec<Pot>,
    // survival
    items: [Vec<[f64; 2]>; 3], taken: [Vec<usize>; 3], night: bool, round: i32, pt: f64, fuel: f64, fs: Fs, next_out: f64, fs_t: f64, flash: f64, mons: Vec<Mon>, mid: u32,
}

fn kidx(k: &str) -> Option<usize> { match k { "c" => Some(0), "a" => Some(1), "w" => Some(2), _ => None } }

impl BRoom {
    pub fn new(id: u32, mode: Mode) -> BRoom {
        let mut r = BRoom { id, mode, players: Vec::new(), born: now_ms(), t: 0.0, nid: 1, pj: vec![], bm: vec![], zn: vec![], tn: vec![], bh: vec![], tr: vec![], sb: vec![], sb_t: -9.0, pots: vec![],
            items: [vec![], vec![], vec![]], taken: [vec![], vec![], vec![]], night: false, round: 1, pt: 0.0, fuel: 100.0, fs: Fs::On, next_out: 1e9, fs_t: 0.0, flash: 0.0, mons: vec![], mid: 1 };
        if mode == Mode::Magic {
            r.pots = (0..32).map(|i| { let q = free_spot(1.0, 6.0, 330.0, 3.5); Pot { x: q[0], z: q[1], k: if i % 2 != 0 { b'm' } else { b'l' }, on: true, t: 0.0 } }).collect();
        } else {
            r.items = [gen(40, 0.8, 8.0, 300.0), gen(30, 1.0, 6.0, 320.0), gen(24, 1.0, 12.0, 320.0)];
            r.reset();
        }
        r
    }
    fn magic(&self) -> bool { self.mode == Mode::Magic }
    fn idx(&self, id: u32) -> Option<usize> { if id == 0 { None } else { self.players.iter().position(|p| p.id == id) } }

    // ---------- messaging ----------
    fn send(&self, o: &Value, except: Option<u32>) { let s = utf(o); for p in &self.players { if Some(p.id) != except && p.on() { p.tx(&s); } } }
    fn to(&self, id: u32, o: Value) { if let Some(i) = self.idx(id) { let p = &self.players[i]; if p.on() { p.tx(&utf(&o)); } } }
    fn ev(&self, x: &str, b: Option<i32>, c: Option<&str>) {
        let mut o = json!({"t": "ev", "x": x});
        if let Some(b) = b { o["b"] = json!(b); } if let Some(c) = c { o["c"] = json!(c); }
        self.send(&o, None);
    }

    // ---------- survival ----------
    fn reset(&mut self) {
        self.night = false; self.round = 1; self.pt = 0.0; self.fuel = 100.0; self.fs = Fs::On; self.next_out = 1e9; self.fs_t = 0.0;
        self.flash = 0.0; self.mons.clear(); self.mid = 1; self.taken = [vec![], vec![], vec![]];
        for p in &mut self.players { p.dead = false; }
    }
    fn fire_on(&self) -> bool { self.fuel > 0.0 && self.fs != Fs::Out }
    fn relight(&mut self) {
        self.fs = Fs::On;
        self.next_out = if self.round >= 4 && self.pt < night_len(self.round) - 15.0 { self.pt + 8.0 + rnd01() * 10.0 } else { 1e9 };
    }
    fn start_night(&mut self, al: &[[f64; 2]]) {
        self.night = true; self.pt = 0.0; self.fs = Fs::On; self.fs_t = 0.0; self.flash = 2.0;
        self.next_out = night_len(self.round) * (0.25 + rnd01() * 0.4);
        let n = 1 + (self.round as f64 / 2.0).ceil() as i32;
        for _ in 0..n {
            let o = if !al.is_empty() { al[(rnd01() * al.len() as f64).floor() as usize] } else { [0.0, 0.0] };
            let a = rnd01() * 6.28; let r = 40.0 + rnd01() * 15.0;
            let mut x = o[0] + a.cos() * r; let mut z = o[1] + a.sin() * r; let k = x.hypot(z);
            if k > 180.0 { x *= 180.0 / k; z *= 180.0 / k; }
            let spd = 4.5 + self.round as f64 * 0.95 + rnd01() * 0.8;
            self.mons.push(Mon { id: self.mid, x, z, spd }); self.mid += 1;
        }
    }
    fn dawn(&mut self) {
        self.round += 1; self.night = false; self.pt = 0.0; self.fuel = 100.0; self.fs = Fs::On; self.next_out = 1e9; self.mons.clear();
        self.taken = [vec![], vec![], vec![]];
        for p in &mut self.players { p.dead = false; }
    }
    fn tick_surv(&mut self, dt: f64) {
        let al: Vec<[f64; 2]> = self.players.iter().filter(|p| p.live()).map(|p| [p.x, p.z]).collect();
        self.pt += dt; self.flash = (self.flash - dt).max(0.0);
        if !self.night { if self.pt >= day_len(self.round) { self.start_night(&al); } return; }
        if self.pt >= night_len(self.round) {
            if self.round >= 10 { self.ev("🏆 The whole world survived all 10 nights! Starting over…", Some(1), Some("#fc3")); self.reset(); } else { self.dawn(); }
            return;
        }
        if self.fuel > 0.0 {
            if self.fs == Fs::On && self.pt >= self.next_out { self.fs = Fs::Warn; self.fs_t = 1.6; }
            else if self.fs == Fs::Warn { self.fs_t -= dt; if self.fs_t <= 0.0 { self.fs = Fs::Out; self.fs_t = 25.0; } }
            else if self.fs == Fs::Out { self.fs_t -= dt; if self.fs_t <= 0.0 { self.relight(); } }
            if self.fire_on() && al.iter().any(|p| (p[0] - ZC[0]).hypot(p[1] - ZC[1]) < ZR) { self.fuel = (self.fuel - dt * (2.0 + self.round as f64 * 0.5)).max(0.0); }
        }
        let fire = self.fire_on(); let flash = self.flash;
        for m in &mut self.mons {
            let mut t: Option<[f64; 2]> = None; let mut bd = 1e9;
            for p in &al { let d = (p[0] - m.x).hypot(p[1] - m.z); if d < bd { bd = d; t = Some(*p); } }
            if let Some(t) = t { let d = if bd != 0.0 { bd } else { 1.0 }; let s = m.spd * (if flash > 0.0 { 0.3 } else { 1.0 }) * dt; m.x += (t[0] - m.x) / d * s; m.z += (t[1] - m.z) / d * s; }
            if fire {
                let ex = m.x - ZC[0]; let ez = m.z - ZC[1]; let ed = { let h = ex.hypot(ez); if h != 0.0 { h } else { 1.0 } };
                if ed < ZR + 2.6 { m.x = ZC[0] + ex / ed * (ZR + 2.6); m.z = ZC[1] + ez / ed * (ZR + 2.6); }
            }
        }
        if al.is_empty() && self.players.iter().any(|p| p.joined && p.on()) { self.ev("💀 Everyone fell! The world resets…", Some(1), Some("#f55")); self.reset(); }
    }
    fn broadcast_s(&mut self) {
        let all: Vec<&P> = self.players.iter().filter(|p| p.on()).collect();
        let joined = all.iter().filter(|p| p.joined).count();
        let vis: Vec<(u32, String)> = all.iter().filter(|p| p.joined && !p.dead).map(|p| (p.id, json!({"id": p.id, "n": p.n, "c": p.c, "x": p.x, "y": p.y, "z": p.z, "r": p.r, "m": p.m}).to_string())).collect();
        let w = json!({"ph": if self.night { "night" } else { "day" }, "rd": self.round, "pt": fix(self.pt, 2), "fu": fix(self.fuel, 1), "fs": self.fs.s(), "fl": fix(self.flash, 2), "on": joined, "al": vis.len()}).to_string();
        let m = Value::Array(self.mons.iter().map(|m| json!([m.id, fix(m.x, 2), fix(m.z, 2)])).collect()).to_string();
        for p in all {
            let list: Vec<&str> = vis.iter().filter(|(id, _)| *id != p.id).map(|(_, s)| s.as_str()).collect();
            p.tx(&Utf8Bytes::from(format!("{{\"t\":\"w\",\"p\":[{}],\"w\":{},\"m\":{}}}", list.join(","), w, m)));
        }
    }

    // ---------- magic arena ----------
    fn spawn_pt(&self) -> [f64; 2] { free_spot(1.5, 15.0, 260.0, 2.5) }
    fn respawn(&mut self, pi: usize) {
        let [x, z] = self.spawn_pt();
        let p = &mut self.players[pi];
        p.dead = false; p.hp = 100.0; p.mana = 100.0; p.sh = 0.0; p.sh_t = 0.0; p.slow = 0.0; p.root = 0.0; p.burn = 0.0; p.inv = 2.5; p.tw = 0.0; p.tw_i = 0.0; p.bh_a = 0.0;
        p.x = x; p.z = z; p.y = th(x, z) + 0.1; p.tg = 0;
        let id = p.id; self.to(id, json!({"t": "fx", "k": "resp", "x": x, "z": z}));
    }
    fn dmg(&mut self, pi: usize, amt: f64, by: u32, sn: &str, quiet: bool) {
        let mut amt = amt;
        { let p = &self.players[pi]; if p.dead || p.inv > 0.0 || amt <= 0.0 { return; } }
        let a0 = amt; let shielded;
        {
            let p = &mut self.players[pi]; shielded = p.sh > 0.0;
            if p.sh > 0.0 { let a = p.sh.min(amt); p.sh -= a; amt -= a; if p.sh <= 0.01 { p.sh = 0.0; p.sh_t = 0.0; } }
            if amt > 0.0 { p.hp -= amt; }
        }
        let (pid, px, py, pz) = { let p = &self.players[pi]; (p.id, p.x, p.y, p.z) };
        if !quiet {
            self.to(by, json!({"t": "dm", "id": pid, "a": jsround(a0), "s": if shielded && amt <= 0.0 { 1 } else { 0 }, "x": r2(px), "y": r2(py + 4.6), "z": r2(pz)}));
            self.to(pid, json!({"t": "hurt", "a": jsround(a0), "by": by}));
        }
        if self.players[pi].hp <= 0.0 { self.kill(pi, by, sn); }
    }
    fn kill(&mut self, pi: usize, by: u32, sn: &str) {
        { let p = &mut self.players[pi]; p.dead = true; p.resp_t = 4.0; p.hp = 0.0; p.d += 1; p.sh = 0.0; p.sh_t = 0.0; p.burn = 0.0; p.slow = 0.0; p.root = 0.0; p.tg = 0; p.tw = 0.0; p.bh_a = 0.0; }
        let pid = self.players[pi].id; let pn = self.players[pi].n.clone();
        let ki = self.idx(by).filter(|&k| k != pi);
        let mut kid = 0;
        if let Some(k) = ki {
            { let kp = &mut self.players[k]; kp.k += 1; kp.streak += 1; kp.hp = (kp.hp + 20.0).min(100.0); kp.mana = (kp.mana + 25.0).min(100.0); }
            let (kn, ks) = (self.players[k].n.clone(), self.players[k].streak); kid = self.players[k].id;
            self.ev(&format!("💀 {} was destroyed by {} ({})", pn, kn, sn), None, None);
            if ks >= 3 { self.ev(&format!("🔥 {} is on a {} kill streak!", kn, ks), Some(1), Some("#fc3")); }
        } else { self.ev(&format!("💀 {} fizzled out", pn), None, None); }
        self.players[pi].streak = 0;
        self.to(pid, json!({"t": "dead", "by": kid}));
    }
    fn kb(&self, pi: usize, dx: f64, dz: f64, f: f64, up: f64) {
        let l = { let h = dx.hypot(dz); if h != 0.0 { h } else { 1.0 } };
        self.to(self.players[pi].id, json!({"t": "fx", "k": "kb", "x": fix(dx / l * f, 1), "z": fix(dz / l * f, 1), "y": up}));
    }

    fn cast(&mut self, pi: usize, m: &Value) {
        let (dead, joined, pid) = { let p = &self.players[pi]; (p.dead, p.joined, p.id) };
        if dead || !joined { return; }
        let i = ji(m, "s"); if i < 0 { return; } let i = i as usize;
        let Some(s) = data().sp.get(i) else { return };
        let now = now_ms();
        if now < self.players[pi].cd[i] { return; }
        if self.players[pi].mana < s.cost { self.to(pid, json!({"t": "nm"})); return; }
        let mut dx = num(jf(m, "dx"), 1.0); let mut dy = num(jf(m, "dy"), 1.0); let mut dz = num(jf(m, "dz"), 1.0); let dl = hyp3(dx, dy, dz);
        if dl < 0.1 { return; } dx /= dl; dy /= dl; dz /= dl;
        if s.k == Sk::Torn && dx.hypot(dz) < 0.05 { return; }
        { let p = &mut self.players[pi]; p.mana -= s.cost; p.cd[i] = now + s.cd * 1000.0 - 80.0; p.sp = i as i32; }
        let (px, py, pz) = { let p = &self.players[pi]; (p.x, p.y, p.z) };
        let ox = px + dx * 1.2; let oz = pz + dz * 1.2; let oy = (py + 2.8 + dy * 1.2).max(th(ox, oz) + 0.3);
        let ground = |m: &Value| -> (f64, f64) {
            let mut ax = num(jf(m, "ax"), 250.0); let mut az = num(jf(m, "az"), 250.0); let hx = ax - px; let hz = az - pz; let hd = hx.hypot(hz);
            if hd > s.range { ax = px + hx / hd * s.range; az = pz + hz / hd * s.range; }
            let k = ax.hypot(az); if k > 185.0 { ax *= 185.0 / k; az *= 185.0 / k; }
            (ax, az)
        };
        match s.k {
            Sk::Proj => {
                let n = if s.n3 > 0.0 { s.n3 as i32 } else { 1 }; let mut a: Vec<Value> = vec![];
                for j in 0..n {
                    let (mut ddx, mut ddz) = (dx, dz);
                    if n > 1 { let ang = (j as f64 - (n - 1) as f64 / 2.0) * s.spread; let (c, sn) = (ang.cos(), ang.sin()); ddx = dx * c - dz * sn; ddz = dx * sn + dz * c; }
                    let id = self.nid; self.nid += 1;
                    self.pj.push(Pj { id, s: i, o: pid, x: ox, y: oy, z: oz, dx: ddx, dy, dz: ddz, life: s.life });
                    a.push(json!([id, fix(ddx, 3), fix(dy, 3), fix(ddz, 3)]));
                }
                self.send(&json!({"t": "pj", "o": pid, "s": i, "x": r2(ox), "y": r2(oy), "z": r2(oz), "v": s.v, "a": a}), None);
            }
            Sk::Beam => {
                let id = self.nid; self.nid += 1;
                let sk = match m.get("sk").and_then(|v| v.as_f64()) { Some(v) if v == 1.0 || v == 2.0 => v as i32, _ => 0 };
                self.bm.push(Bm { id, s: i, o: pid, x: ox, y: oy, z: oz, dx, dy, dz, t: s.delay });
                self.send(&json!({"t": "bm", "id": id, "o": pid, "x": r2(ox), "y": r2(oy), "z": r2(oz), "dx": fix(dx, 3), "dy": fix(dy, 3), "dz": fix(dz, 3), "d": s.delay, "len": s.len, "w": s.w, "sk": sk}), None);
            }
            Sk::Trap => {
                let (ax, az) = ground(m);
                let mine: Vec<usize> = self.tr.iter().enumerate().filter(|(_, t)| t.o == pid).map(|(i, _)| i).collect();
                if mine.len() >= 3 { let old = self.tr.remove(mine[0]); self.send(&json!({"t": "tx", "id": old.id}), None); }
                let id = self.nid; self.nid += 1;
                self.tr.push(Tr { id, o: pid, x: ax, z: az, y: th(ax, az), arm: s.arm, life: s.life });
                self.send(&json!({"t": "tr", "id": id, "o": pid, "x": r2(ax), "z": r2(az), "arm": s.arm}), None);
            }
            Sk::Zone => {
                let (ax, az) = ground(m); let id = self.nid; self.nid += 1;
                self.zn.push(Zn { id, s: i, o: pid, x: ax, z: az, t: s.delay });
                self.send(&json!({"t": "zn", "id": id, "s": i, "o": pid, "x": r2(ax), "z": r2(az), "d": s.delay, "r": s.rad}), None);
            }
            Sk::Torn => {
                let hl = dx.hypot(dz); let ux = dx / hl; let uz = dz / hl; let id = self.nid; self.nid += 1;
                while let Some(ti) = self.tn.iter().position(|t| t.o == pid) { self.tn_end_at(ti, false); }   // one tornado per caster
                let sx = px + ux * 2.6; let sz = pz + uz * 2.6;
                self.tn.push(Tn { id, o: pid, x: sx, z: sz, dx: ux, dz: uz, run: 0.0, st: 0, vic: 0, t: 0.0 });
                self.send(&json!({"t": "tn0", "id": id, "o": pid, "x": r2(sx), "z": r2(sz), "dx": fix(ux, 3), "dz": fix(uz, 3)}), None);
            }
            Sk::Bh => {
                let (ax, az) = ground(m); let id = self.nid; self.nid += 1;
                self.players[pi].bu = true; self.bh.push(Bh { id, o: pid, x: ax, z: az, age: 0.0 });
                self.send(&json!({"t": "bh", "id": id, "o": pid, "x": r2(ax), "z": r2(az), "r": s.rad, "c": s.core, "life": s.life, "fade": s.fade}), None);
            }
            Sk::Blink => {
                let hl = dx.hypot(dz);
                self.send(&json!({"t": "cs", "o": pid, "s": i, "x": r2(px), "y": r2(py), "z": r2(pz)}), None);
                self.to(pid, json!({"t": "fx", "k": "blink", "x": if hl > 0.2 { fix(dx / hl, 3) } else { 0.0 }, "z": if hl > 0.2 { fix(dz / hl, 3) } else { 0.0 }, "d": s.dist}));
            }
            Sk::Shield => {
                { let p = &mut self.players[pi]; p.sh = s.abs; p.sh_t = s.dur; }
                self.send(&json!({"t": "cs", "o": pid, "s": i, "x": r2(px), "y": r2(py), "z": r2(pz)}), None);
            }
        }
    }
    fn tn_end_at(&mut self, ti: usize, hit: bool) {
        let t = self.tn.remove(ti);
        if t.vic != 0 { if let Some(v) = self.idx(t.vic) { self.players[v].tw = 0.0; self.players[v].tw_i = 1.6; } }
        self.send(&json!({"t": "tnx", "id": t.id, "x": r2(t.x), "z": r2(t.z), "h": if hit { 1 } else { 0 }}), None);
    }
    /// first tree / wall / crystal the projectile's path crosses this tick (segment vs. vertical cylinder)
    fn obs_hit(&self, a: [f64; 3], b: [f64; 3], pr: f64) -> Option<(f64, f64, f64, Obs)> {
        let (vx, vz) = (b[0] - a[0], b[2] - a[2]); let l2 = vx * vx + vz * vz; let ln = { let s = l2.sqrt(); if s != 0.0 { s } else { 1.0 } };
        let mut best: Option<(f64, f64, f64, Obs)> = None; let mut bt = 2.0; let reach = ln + 8.0;
        for o in &data().obs {
            if (o.x - a[0]).abs() > reach || (o.z - a[2]).abs() > reach { continue; }
            let rr = o.r + pr * 0.5;
            let t = if l2 > 0.0 { (((o.x - a[0]) * vx + (o.z - a[2]) * vz) / l2).max(0.0).min(1.0) } else { 0.0 };
            let dd = (a[0] + vx * t - o.x).hypot(a[2] + vz * t - o.z); if dd >= rr { continue; }
            let te = (t - (rr * rr - dd * dd).sqrt() / ln).max(0.0); let y = a[1] + (b[1] - a[1]) * te; let g0 = th(o.x, o.z);
            if y < g0 - 0.5 || y > g0 + o.h { continue; }
            if te < bt { bt = te; best = Some((a[0] + vx * te, y, a[2] + vz * te, *o)); }
        }
        best
    }
    fn seg_hit(p: &P, a: [f64; 3], b: [f64; 3], rad: f64) -> bool {
        for cy in [1.0, 2.4, 3.6] { if seg_dist(a, b, [p.x, p.y + cy, p.z]) <= rad + 1.0 { return true; } }
        false
    }
    fn impact(&mut self, q: &Pj, s: &Spell, hit: Option<usize>, x: f64, y: f64, z: f64, ex: Option<(u8, Option<Obs>)>) {
        let by = q.o;
        let k = if hit.is_some() { "p".to_string() } else { match ex { Some((k, _)) => (k as char).to_string(), None => "g".to_string() } };
        let mut o = json!({"t": "px", "id": q.id, "s": q.s, "x": r2(x), "y": r2(y), "z": r2(z), "h": if hit.is_some() { 1 } else { 0 }, "k": k});
        if let Some((_, Some(ob))) = ex { o["ob"] = json!([ob.x, ob.z, fix(ob.r, 2), fix(ob.h, 2), (ob.k as char).to_string()]); }
        self.send(&o, None);
        if s.splash > 0.0 {
            for pi in 0..self.players.len() {
                { let p = &self.players[pi]; if !p.live() || p.id == by { continue; } }
                let (px, py, pz) = { let p = &self.players[pi]; (p.x, p.y, p.z) };
                let d = hyp3(px - x, py + 2.4 - y, pz - z);
                if Some(pi) == hit { self.dmg(pi, s.dmg, by, &s.n, false); }
                else if d < s.splash + 0.8 { self.dmg(pi, s.dmg * 0.6 * (1.0 - d / (s.splash + 0.8)), by, &s.n, false); }
                else { continue; }
                if !self.players[pi].dead { self.players[pi].burn = 3.0; self.players[pi].burn_by = by; }
            }
        } else if let Some(h) = hit {
            self.dmg(h, s.dmg, by, &s.n, false);
            if !self.players[h].dead {
                if s.slow > 0.0 { self.players[h].slow = self.players[h].slow.max(s.slow); }
                if s.kb > 0.0 { self.kb(h, q.dx, q.dz, s.kb, 9.0); }
            }
        }
    }

    fn tick_magic(&mut self, dt: f64) {
        self.t += dt;
        let sp = &data().sp;
        // players
        for pi in 0..self.players.len() {
            if !self.players[pi].joined { continue; }
            if self.players[pi].inv > 0.0 { self.players[pi].inv -= dt; }
            if !self.players[pi].on() { continue; }
            if self.players[pi].dead { self.players[pi].resp_t -= dt; if self.players[pi].resp_t <= 0.0 { self.respawn(pi); } continue; }
            { let p = &mut self.players[pi];
              p.mana = (p.mana + dt * 5.0).min(100.0);
              if p.sh_t > 0.0 { p.sh_t -= dt; if p.sh_t <= 0.0 { p.sh = 0.0; } }
              if p.slow > 0.0 { p.slow -= dt; } if p.root > 0.0 { p.root -= dt; } }
            if self.players[pi].burn > 0.0 { self.players[pi].burn -= dt; let by = self.players[pi].burn_by; self.dmg(pi, 3.0 * dt, by, "Burning", true); }
            { let p = &mut self.players[pi]; if p.tw > 0.0 { p.tw -= dt; } if p.tw_i > 0.0 { p.tw_i -= dt; } }
            if self.players[pi].bh_a > 0.0 && self.t - self.players[pi].bh_f >= 0.5 {
                let (a, by) = (self.players[pi].bh_a, self.players[pi].bh_by); self.players[pi].bh_a = 0.0; self.players[pi].bh_f = self.t; self.dmg(pi, a, by, "Black Hole", false);
            }
        }
        // tornadoes: roll along the ground like a walker; the first enemy they touch is lifted and twirled
        let tns = &sp[10];
        for i in (0..self.tn.len()).rev() {
            let t = self.tn[i];
            if t.st == 1 {
                self.tn[i].t -= dt;
                let v = self.idx(t.vic);
                match v { Some(v) if self.players[v].live() && self.tn[i].t > 0.0 => { self.tn[i].x = self.players[v].x; self.tn[i].z = self.players[v].z; } _ => { self.tn_end_at(i, true); } }
                continue;
            }
            let st = tns.v * dt; let nx = t.x + t.dx * st; let nz = t.z + t.dz * st; let g0 = th(t.x, t.z); let g1 = th(nx, nz);
            let hit = self.players.iter().position(|p| p.id != t.o && p.live() && !(p.inv > 0.0) && !(p.tw > 0.0) && !(p.tw_i > 0.0) && (p.x - nx).hypot(p.z - nz) < tns.r + 0.9 && (p.y - g1).abs() < 4.5);
            if let Some(h) = hit {
                let hid = self.players[h].id; let (hx, hz) = (self.players[h].x, self.players[h].z);
                { let tt = &mut self.tn[i]; tt.st = 1; tt.vic = hid; tt.t = tns.twirl; tt.x = hx; tt.z = hz; }
                self.players[h].tw = tns.twirl;
                self.to(hid, json!({"t": "fx", "k": "tw", "d": tns.twirl}));
                self.send(&json!({"t": "tnh", "id": t.id, "v": hid}), None);
                continue;
            }
            self.tn[i].run += st; let run = self.tn[i].run;
            if (g1 - g0) / st > 1.3 || self.obs_hit([t.x, g0 + 1.0, t.z], [nx, g1 + 1.0, nz], tns.r * 0.6).is_some() || nx.hypot(nz) > 188.0 || run > tns.life { self.tn_end_at(i, false); continue; }
            self.tn[i].x = nx; self.tn[i].z = nz;
        }
        // black holes: pull is applied client-side from the same centre; damage is decided here
        let bhs = &sp[11];
        for i in (0..self.bh.len()).rev() {
            self.bh[i].age += dt; let b = self.bh[i];
            if b.age >= bhs.life { self.bh.remove(i); self.send(&json!({"t": "bhx", "id": b.id}), None); continue; }
            let gy = th(b.x, b.z);
            for p in self.players.iter_mut() {
                if !p.live() || p.id == b.o || (p.y - gy).abs() > 7.0 { continue; }
                let d = (p.x - b.x).hypot(p.z - b.z); if d > bhs.rad { continue; }
                p.bh_a += (if d < bhs.core { bhs.d_core } else { bhs.d_edge }) * dt; p.bh_by = b.o;
            }
        }
        // projectiles
        for i in (0..self.pj.len()).rev() {
            let q = self.pj[i]; let s = &sp[q.s]; let st = s.v * dt;
            let (bx, by, bz) = (q.x + q.dx * st, q.y + q.dy * st, q.z + q.dz * st);
            let hit = self.players.iter().position(|p| p.id != q.o && p.live() && Self::seg_hit(p, [q.x, q.y, q.z], [bx, by, bz], s.r));
            let gy = th(bx, bz);
            if let Some(h) = hit { self.pj.remove(i); let (hx, hy, hz) = (self.players[h].x, self.players[h].y, self.players[h].z); self.impact(&q, s, Some(h), hx, hy + 2.4, hz, None); continue; }
            if let Some((ox, oy, oz, ob)) = self.obs_hit([q.x, q.y, q.z], [bx, by, bz], s.r) { self.pj.remove(i); self.impact(&q, s, None, ox, oy, oz, Some((ob.k, Some(ob)))); continue; }
            if by < gy + 0.1 || bx.hypot(bz) > 200.0 { self.pj.remove(i); self.impact(&q, s, None, bx, by.max(gy), bz, Some((if by < gy + 0.1 { b'g' } else { b'a' }, None))); continue; }
            { let qq = &mut self.pj[i]; qq.x = bx; qq.y = by; qq.z = bz; qq.life -= st; }
            if self.pj[i].life <= 0.0 { self.pj.remove(i); self.impact(&q, s, None, bx, by, bz, Some((b'a', None))); }
        }
        // beams
        for i in (0..self.bm.len()).rev() {
            self.bm[i].t -= dt; if self.bm[i].t > 0.0 { continue; }
            let b = self.bm.remove(i); let s = &sp[b.s];
            let (ex, ey, ez) = (b.x + b.dx * s.len, b.y + b.dy * s.len, b.z + b.dz * s.len);
            self.send(&json!({"t": "bf", "id": b.id}), None);
            for pi in 0..self.players.len() {
                if !self.players[pi].live() || self.players[pi].id == b.o { continue; }
                let p = &self.players[pi]; let mut md = 1e9f64;
                for cy in [1.0, 2.4, 3.6] { md = md.min(seg_dist([b.x, b.y, b.z], [ex, ey, ez], [p.x, p.y + cy, p.z])); }
                if md <= s.w + 0.8 { self.dmg(pi, s.dmg, b.o, &s.n, false); }
            }
        }
        // zones (thunder / meteor)
        for i in (0..self.zn.len()).rev() {
            self.zn[i].t -= dt; if self.zn[i].t > 0.0 { continue; }
            let z = self.zn.remove(i); let s = &sp[z.s];
            let near: Option<Vec<Value>> = if z.s == 9 || z.s == 4 {
                Some(data().obs.iter().filter(|o| (o.x - z.x).hypot(o.z - z.z) < s.rad * 1.6 + o.r).take(8).map(|o| json!([o.x, o.z, fix(o.r, 2), fix(o.h, 2), (o.k as char).to_string()])).collect())
            } else { None };
            let mut o = json!({"t": "zf", "id": z.id, "s": z.s, "x": z.x, "z": z.z}); if let Some(n) = near { o["ob"] = json!(n); }
            self.send(&o, None);
            for pi in 0..self.players.len() {
                if !self.players[pi].live() || self.players[pi].id == z.o { continue; }
                let (px, pz, py) = { let p = &self.players[pi]; (p.x, p.z, p.y) };
                let d = (px - z.x).hypot(pz - z.z);
                if d > s.rad + 0.8 || py > th(z.x, z.z) + 10.0 { continue; }
                let amt = if z.s == 9 { s.dmg * (1.0 - 0.6 * d / (s.rad + 0.8)) } else { s.dmg };
                self.dmg(pi, amt, z.o, &s.n, false);
                if s.kb > 0.0 && !self.players[pi].dead { self.kb(pi, px - z.x, pz - z.z, s.kb, 11.0); }
            }
        }
        // traps
        let ts = &sp[3];
        for i in (0..self.tr.len()).rev() {
            self.tr[i].life -= dt; let t = self.tr[i];
            if t.life <= 0.0 { self.tr.remove(i); self.send(&json!({"t": "tx", "id": t.id}), None); continue; }
            if t.arm > 0.0 { self.tr[i].arm -= dt; continue; }
            for pi in 0..self.players.len() {
                let p = &self.players[pi];
                if !p.live() || p.id == t.o || p.inv > 0.0 { continue; }
                if (p.x - t.x).hypot(p.z - t.z) < ts.rad && (p.y - t.y).abs() < 3.5 {
                    self.tr.remove(i); self.send(&json!({"t": "tx", "id": t.id, "g": 1, "x": t.x, "z": t.z}), None);
                    self.players[pi].root = ts.root; self.dmg(pi, ts.dmg, t.o, &ts.n, false);
                    break;
                }
            }
        }
        // potions
        for i in 0..self.pots.len() {
            let q = self.pots[i];
            if !q.on { self.pots[i].t -= dt; if self.pots[i].t <= 0.0 { self.pots[i].on = true; self.send(&json!({"t": "pr", "i": i}), None); } continue; }
            for pi in 0..self.players.len() {
                let p = &self.players[pi]; if !p.live() { continue; }
                let have = if q.k == b'l' { p.bag_l } else { p.bag_m }; if have >= 5 { continue; }
                if (p.x - q.x).hypot(p.z - q.z) < 4.5 && (p.y - th(q.x, q.z)).abs() < 7.0 {
                    let pid = p.id;
                    if q.k == b'l' { self.players[pi].bag_l += 1 } else { self.players[pi].bag_m += 1 }
                    self.pots[i].on = false; self.pots[i].t = 18.0;
                    self.send(&json!({"t": "pg", "i": i, "k": (q.k as char).to_string(), "o": pid}), None);
                    break;
                }
            }
        }
    }
    fn broadcast_m(&mut self) {
        let on: Vec<usize> = (0..self.players.len()).filter(|&i| self.players[i].joined && self.players[i].on()).collect();
        let vis: Vec<(u32, String)> = on.iter().map(|&i| &self.players[i]).filter(|p| !p.dead).map(|p| (p.id, json!({"id": p.id, "n": p.n, "c": p.c, "x": p.x, "y": p.y, "z": p.z, "r": p.r, "m": p.m, "hp": jsround(p.hp), "sh": if p.sh > 0.0 || p.inv > 0.0 { 1 } else { 0 }, "tg": p.tg, "sp": p.sp}).to_string())).collect();
        if self.t - self.sb_t > 1.0 {
            self.sb_t = self.t;
            let mut rows: Vec<(String, i32, i32)> = on.iter().map(|&i| (self.players[i].n.clone(), self.players[i].k, self.players[i].d)).collect();
            rows.sort_by(|a, b| b.1.cmp(&a.1).then(a.2.cmp(&b.2)));
            self.sb = rows.into_iter().take(5).map(|r| json!([r.0, r.1, r.2])).collect();
        }
        let tn = if self.tn.is_empty() { None } else { Some(Value::Array(self.tn.iter().map(|t| json!([t.id, fix(t.x, 2), fix(t.z, 2)])).collect()).to_string()) };
        let w = json!({"ph": "mg", "rd": 1, "pt": 0, "fu": 0, "fs": "on", "fl": 0, "on": on.len(), "al": vis.len(), "sb": self.sb}).to_string();
        for &i in &on {
            let p = &self.players[i];
            let me = json!({"hp": fix(p.hp, 1), "mn": fix(p.mana, 1), "sh": jsround(p.sh), "sl": fix(p.slow.max(0.0), 1), "rt": fix(p.root.max(0.0), 1), "bn": fix(p.burn.max(0.0), 1), "bl": p.bag_l, "bm": p.bag_m, "k": p.k, "d": p.d, "st": p.streak, "dead": if p.dead { 1 } else { 0 }}).to_string();
            let list: Vec<&str> = vis.iter().filter(|(id, _)| *id != p.id).map(|(_, s)| s.as_str()).collect();
            let mut s = format!("{{\"t\":\"w\",\"p\":[{}],\"w\":{},\"m\":[],\"me\":{}", list.join(","), w, me);
            if let Some(tn) = &tn { s.push_str(",\"tn\":"); s.push_str(tn); }
            s.push('}');
            p.tx(&Utf8Bytes::from(s));
        }
    }

    // ---------- messages ----------
    fn remove_player(&mut self, pid: u32, hub: &Hub, key: RoomKey) {
        let Some(i) = self.idx(pid) else { return };
        let p = self.players.remove(i);
        if p.joined { self.ev(&format!("➖ {} left", p.n), None, None); }
        hub.released(key, pid, p.sid.as_deref());
    }
    fn on_msg(&mut self, pi: usize, m: &Value) {
        let magic = self.magic();
        let t = m.get("t").and_then(|t| t.as_str()).unwrap_or("");
        match t {
            "j" => {
                let n = take_chars(&strip_chars(&jstr_or(m, "n", "Player"), &['<', '>']), 16);
                let c = ji(m, "c").max(0).min(3);
                let joined_now = { let p = &mut self.players[pi]; p.n = if n.is_empty() { "Player".into() } else { n }; p.c = c; if !p.joined { p.joined = true; true } else { false } };
                if joined_now { let n = self.players[pi].n.clone(); self.ev(&format!("➕ {} joined", n), None, None); }
            }
            "s" => {
                if self.players[pi].dead { return; }
                let tg = ji(m, "tg"); let spi = ji(m, "sp");
                let tg_ok = self.idx(tg as u32).is_some() && tg >= 0 && tg as u32 != self.players[pi].id;
                let p = &mut self.players[pi];
                p.x = num(jf(m, "x"), 250.0); p.y = num(jf(m, "y"), 100.0); p.z = num(jf(m, "z"), 250.0); p.r = num(jf(m, "r"), 20.0); p.m = if jtruthy(m, "m") { 1 } else { 0 }; p.c = ji(m, "c").max(0).min(3);
                if magic { p.tg = if tg_ok { tg as u32 } else { 0 }; p.sp = spi.max(0).min(data().sp.len() as i32 - 1); }
            }
            "chat" => {
                let now = now_ms();
                if !self.players[pi].joined || now - self.players[pi].lc < 800.0 { return; }
                self.players[pi].lc = now;
                let x = take_chars(strip_chars(&jstr_or(m, "x", ""), &['<', '>']).trim(), 120);
                if !x.is_empty() { let p = &self.players[pi]; let o = json!({"t": "chat", "n": p.n, "x": x, "d": if p.dead { 1 } else { 0 }}); self.send(&o, None); }
            }
            _ if magic => {
                if t == "cast" { self.cast(pi, m); }
                else if t == "drink" && !self.players[pi].dead {
                    let k = if m.get("k").and_then(|k| k.as_str()) == Some("m") { b'm' } else { b'l' };
                    let p = &mut self.players[pi];
                    let (have, need) = if k == b'l' { (p.bag_l, p.hp < 100.0) } else { (p.bag_m, p.mana < 100.0) };
                    if have > 0 && need {
                        if k == b'l' { p.bag_l -= 1; p.hp = (p.hp + 45.0).min(100.0); } else { p.bag_m -= 1; p.mana = (p.mana + 60.0).min(100.0); }
                        let pid = p.id; self.send(&json!({"t": "drk", "o": pid, "k": (k as char).to_string()}), None);
                    }
                }
            }
            "hit" => {
                let id = ji(m, "id");
                let (px, pz) = (self.players[pi].x, self.players[pi].z);
                if let Some(mo) = self.mons.iter_mut().find(|q| q.id as i32 == id) {
                    let dx = px - mo.x; let dz = pz - mo.z; let d = { let h = dx.hypot(dz); if h != 0.0 { h } else { 1.0 } };
                    if d < 8.0 { mo.x -= dx / d * 5.0; mo.z -= dz / d * 5.0; }
                }
            }
            "die" => {
                if !self.players[pi].dead && self.night {
                    self.players[pi].dead = true;
                    let by = take_chars(&strip_chars(&jstr_or(m, "by", "a monster"), &['<', '>']), 24);
                    let n = self.players[pi].n.clone(); self.ev(&format!("💀 {} was killed by {}", n, by), None, None);
                }
            }
            "get" => {
                let Some(k) = m.get("k").and_then(|k| k.as_str()).and_then(kidx) else { return };
                let i = ji(m, "i"); if i < 0 || i as usize >= self.items[k].len() || self.taken[k].contains(&(i as usize)) { return; }
                let it = self.items[k][i as usize];
                if (self.players[pi].x - it[0]).hypot(self.players[pi].z - it[1]) > 10.0 { return; }   // too far away to have picked it up
                self.taken[k].push(i as usize);
                let kc = ["c", "a", "w"][k]; let pid = self.players[pi].id;
                self.send(&json!({"t": "g", "k": kc, "i": i}), Some(pid));
            }
            "wood" => {
                let p = &self.players[pi];
                if (p.x - ZC[0]).hypot(p.z - ZC[1]) < 7.0 && self.night {
                    if self.fs == Fs::Out { self.relight(); } else if self.fuel < 100.0 { self.fuel = (self.fuel + 30.0).min(100.0); }
                }
            }
            _ => {}
        }
    }
}

impl World for BRoom {
    fn attach(&mut self, a: Attach, _hub: &Hub, _key: RoomKey) {
        let magic = self.magic();
        let resumed = a.resume;
        let pi = if a.resume {
            match self.idx(a.pid) {
                Some(i) => { let p = &mut self.players[i]; p.leave_at = None; p.out = Some(a.out.clone()); p.conn = a.conn; i }
                None => return,   // the old player is already gone: dropping `a.out` closes the socket, the client reconnects as a new player
            }
        } else {
            let mut p = P::new(a.pid, a.sid.clone(), a.out.clone(), a.conn);
            if magic { let [x, z] = self.spawn_pt(); p.x = x; p.z = z; p.y = th(x, z) + 0.1; p.inv = 2.5; }
            self.players.push(p); self.players.len() - 1
        };
        let p = &self.players[pi];
        let mut hi = json!({"t": "hi", "id": p.id, "room": self.id, "max": MAX_PLAYERS, "mode": if magic { "magic" } else { "surv" }, "resumed": resumed});
        if magic {
            let now = now_ms(); let sp = &data().sp;
            hi["tod"] = json!((now - self.born) / 1000.0); hi["deco"] = data().deco.clone();
            hi["sp"] = json!(sp.iter().map(|s| json!([s.cost, s.cd])).collect::<Vec<_>>());
            hi["bu"] = json!(if p.bu { 1 } else { 0 });
            hi["cdl"] = json!([10, 11].iter().map(|&i| fix(((p.cd[i] - now) / 1000.0).max(0.0), 1)).collect::<Vec<_>>());
            hi["pots"] = json!(self.pots.iter().map(|q| json!([q.x, q.z, (q.k as char).to_string(), if q.on { 1 } else { 0 }])).collect::<Vec<_>>());
            hi["sx"] = json!(p.x); hi["sz"] = json!(p.z); hi["dead"] = json!(if p.dead { 1 } else { 0 });
        } else {
            hi["items"] = json!({"c": self.items[0], "a": self.items[1], "w": self.items[2]});
            hi["taken"] = json!({"c": self.taken[0], "a": self.taken[1], "w": self.taken[2]});
            hi["dead"] = json!(if p.dead { 1 } else { 0 });
        }
        p.tx(&utf(&hi));
    }
    fn message(&mut self, pid: u32, conn: u64, m: Value) {
        let Some(pi) = self.idx(pid) else { return };
        if self.players[pi].conn != conn { return; }
        self.on_msg(pi, &m);
    }
    fn detach(&mut self, pid: u32, conn: u64) {
        let Some(pi) = self.idx(pid) else { return };
        let p = &mut self.players[pi];
        if p.conn != conn { return; }   // already replaced by a newer connection
        p.out = None; p.tg = 0;
        // a player that never joined is dropped right away; a joined one may come back within the grace period
        p.leave_at = Some(if p.joined { Instant::now() + GRACE } else { Instant::now() });
    }
    fn kick(&mut self, pid: u32, hub: &Hub, key: RoomKey) { self.remove_player(pid, hub, key); }
    fn step(&mut self, dt: f64, hub: &Hub, key: RoomKey) {
        let now = Instant::now();
        let gone: Vec<u32> = self.players.iter().filter(|p| p.leave_at.map(|t| now >= t).unwrap_or(false) && !p.on()).map(|p| p.id).collect();
        for id in gone { self.remove_player(id, hub, key); }
        if self.magic() { self.tick_magic(dt) } else { self.tick_surv(dt) }
    }
    fn broadcast(&mut self) { if self.magic() { self.broadcast_m() } else { self.broadcast_s() } }
    fn want_close(&mut self, _dt: f64) -> bool { self.players.is_empty() }
}
