//! Port of rift-server.js: Rift Arena 5v5 MOBA. Server-authoritative movement, pathfinding, minions, turrets,
//! jungle, spells, gold, items, fog of war and bots. One `Game` = one match (max 10 humans, rest are bots).
use crate::hub::{Hub, RoomKey};
use crate::rift_data::*;
use crate::util::*;
use crate::world::{Attach, Out, World};
use axum::extract::ws::Utf8Bytes;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::time::{Duration, Instant};

pub use crate::rift_data::defs_msg;

const GRACE: Duration = Duration::from_millis(45_000);
fn need(l: i32) -> f64 { 200.0 + 90.0 * l as f64 }
fn env_f(k: &str, d: f64) -> f64 { std::env::var(k).ok().and_then(|v| v.parse().ok()).filter(|v: &f64| *v != 0.0).unwrap_or(d) }

#[derive(Clone, Copy, PartialEq)] enum Cls { H, M, J, B }
/// Who dealt damage. Copied out of the unit when the attack starts, so delayed hits still work after the attacker died.
#[derive(Clone, Copy)] struct Src { id: u32, cls: u8, team: i32, dmg_mul: f64, mpen: f64 }
#[derive(Clone, Copy)] struct Kb { dx: f64, dz: f64, left: f64 }
#[derive(Clone, Copy)] struct Bn { dmg: f64, until: f64, src: u32, acc: f64 }
#[derive(Clone, Default)]
struct Eff { has_dmg: bool, r: f64, ty: u8, slow: Option<[f64; 2]>, stun: f64, root: f64, kb: f64 }
impl Eff { fn of(a: &Ab) -> Eff { Eff { has_dmg: a.dmg.is_some(), r: a.r, ty: a.ty(), slow: a.slow, stun: a.stun, root: a.root, kb: a.kb } } }

#[derive(Clone)]
struct U {
    id: u32, cls: Cls, team: i32,
    x: f64, z: f64, f: f64, hp: f64, maxhp: f64, ar: f64, mr: f64, rad: f64, r: f64,
    dead: bool, alive: bool, stun: f64, root: f64, air: f64, slow: [f64; 2], haste: [f64; 2], sh: [f64; 2],
    kb: Option<Kb>, bn: Option<Bn>, rev: [f64; 2], atk_t: f64, tg: u32, spd: f64, dmg: f64, range: f64,
    // hero
    ch: usize, name: String, bot: bool, p: Option<u32>, slot: usize, lane: usize, lvl: i32, xp: f64, gold: f64, items: Vec<Option<usize>>,
    k: i32, d: i32, a: i32, cs: i32, resp_t: f64, dir: Option<[f64; 2]>, dir_t: f64, cd: [f64; 12], buffs: Vec<(&'static str, f64)>,
    hit_by: HashMap<u32, f64>, streak: i32, mk: i32, mk_t: f64, hz: bool, hz_t: f64, pot: f64, rc: f64, dirty: bool,
    path: Vec<[f64; 2]>, chase: u32, path_t: f64, mv_t: f64, ai_t: f64, skin: i32, ward_t: f64,
    ap: f64, ad: f64, ms0: f64, hpr: f64, mpr: f64, cdr: f64, mpen: f64, dmg_mul: f64, maxmp: f64, mp: f64, fx: Fx,
    // minion / jungle monster / building
    kd: usize, ln: usize, mpath: Vec<[f64; 2]>, wp: usize, dv: f64, mtype: usize, camp: usize, hx: f64, hz0: f64, rate: f64, back: bool, hit: f64,
    kind: u8, bl_lane: usize, tier: i32, last_hit: f64, stk: i32,
}
impl U {
    fn new(id: u32, cls: Cls, team: i32) -> U {
        U { id, cls, team, x: 0.0, z: 0.0, f: 0.0, hp: 0.0, maxhp: 0.0, ar: 0.0, mr: 0.0, rad: 0.0, r: 0.0, dead: false, alive: true, stun: 0.0, root: 0.0, air: 0.0, slow: [0.0; 2], haste: [0.0; 2], sh: [0.0; 2],
            kb: None, bn: None, rev: [0.0; 2], atk_t: 0.0, tg: 0, spd: 0.0, dmg: 0.0, range: 0.0, ch: 0, name: String::new(), bot: false, p: None, slot: 0, lane: 1, lvl: 1, xp: 0.0, gold: 0.0, items: vec![],
            k: 0, d: 0, a: 0, cs: 0, resp_t: 0.0, dir: None, dir_t: 0.0, cd: [0.0; 12], buffs: vec![], hit_by: HashMap::new(), streak: 0, mk: 0, mk_t: 0.0, hz: false, hz_t: 0.0, pot: 0.0, rc: 0.0, dirty: false,
            path: vec![], chase: 0, path_t: 0.0, mv_t: 0.0, ai_t: 0.0, skin: 0, ward_t: 0.0, ap: 0.0, ad: 0.0, ms0: 0.0, hpr: 0.0, mpr: 0.0, cdr: 0.0, mpen: 0.0, dmg_mul: 0.0, maxmp: 0.0, mp: 0.0, fx: Fx::default(),
            kd: 0, ln: 0, mpath: vec![], wp: 1, dv: 0.0, mtype: 0, camp: 0, hx: 0.0, hz0: 0.0, rate: 0.0, back: false, hit: 0.0, kind: 0, bl_lane: 0, tier: 0, last_hit: -99.0, stk: 0 }
    }
    fn rad_of(&self) -> f64 { if self.cls == Cls::B { self.r } else if self.rad > 0.0 { self.rad } else { 0.8 } }
    fn buff(&self, n: &str, t: f64) -> bool { self.buffs.iter().any(|b| b.0 == n && b.1 > t) }
    fn set_buff(&mut self, n: &'static str, v: f64) { if let Some(b) = self.buffs.iter_mut().find(|b| b.0 == n) { b.1 = v } else { self.buffs.push((n, v)) } }
    fn mv(&mut self, dx: f64, dz: f64, d: f64) -> bool { step_move(&mut self.x, &mut self.z, dx, dz, d) }
    fn cls_c(&self) -> u8 { match self.cls { Cls::H => b'h', Cls::M => b'm', Cls::J => b'j', Cls::B => b'b' } }
}

struct Pjr { id: u32, team: i32, o: u32, x: f64, z: f64, dx: f64, dz: f64, spd: f64, left: f64, w: f64, dmg: f64, ab: usize, hit: Vec<u32>, c: usize, i: usize, ox: f64, oz: f64, wait: f64, beam: bool, life: f64, eb: bool }
struct Zone { id: u32, team: i32, o: u32, x: f64, z: f64, r: f64, t: f64, dmg: f64, eff: Eff, spell: i32, col: u32, echo_k: f64, is_echo: bool }
struct Trap { id: u32, team: i32, o: u32, x: f64, z: f64, r: f64, arm: f64, until: f64, dmg: f64, ab: usize }
struct Bhole { id: u32, team: i32, o: u32, x: f64, z: f64, r: f64, core: f64, t0: f64, until: f64, life: f64, e_d: f64, c_d: f64, p_e: f64, p_c: f64, acc: f64 }
struct Camp { kind: String, x: f64, z: f64, mons: Vec<u32>, resp_t: f64 }
struct Dragon { id: u32, team: i32, t0: f64, x: f64, z: f64, n: usize }
struct Wave { kind: usize, team: i32, x: f64, z: f64, r: f64, delay: f64 }
struct SpawnQ { t: f64, team: i32, ln: usize, kd: usize }
#[derive(Clone, Copy)] enum DqKind { Basic, Plain, Turret(u32) }
struct Dq { t: f64, src: Src, tgt: u32, dmg: f64, kind: DqKind }
struct RP { id: u32, sid: Option<String>, out: Option<Out>, conn: u64, hero: u32, leave_at: Option<Instant> }

pub struct Game {
    id: u32, players: Vec<RP>, idle: f64, t: f64, clk: f64, phase: &'static str, pre: f64, nid: u32, winner: i32, end_t: f64, tk: u64,
    heroes: Vec<U>, minions: Vec<U>, mons: Vec<U>, blds: Vec<U>, pj: Vec<Pjr>, zn: Vec<Zone>, q: Vec<Dq>, traps: Vec<Trap>, bhs: Vec<Bhole>, camps: Vec<Camp>, spawn_q: Vec<SpawnQ>,
    wave: i32, next_wave: f64, kills: [i32; 2], drag: [i32; 2], dvs: Vec<Dragon>, dws: Vec<Wave>, first_blood: bool, msg: [Vec<Value>; 2], vs: [Vec<[f64; 3]>; 2], gold_t: f64, bc: u64,
    pre_s: f64, start_lvl: f64,
}

impl Game {
    pub fn new(id: u32) -> Game {
        let mut g = Game { id, players: vec![], idle: 0.0, t: 0.0, clk: 0.0, phase: "lobby", pre: 25.0, nid: 1, winner: -1, end_t: 0.0, tk: 0, heroes: vec![], minions: vec![], mons: vec![], blds: vec![], pj: vec![], zn: vec![], q: vec![],
            traps: vec![], bhs: vec![], camps: vec![], spawn_q: vec![], wave: 0, next_wave: 20.0, kills: [0; 2], drag: [0; 2], dvs: vec![], dws: vec![], first_blood: false, msg: [vec![], vec![]], vs: [vec![], vec![]], gold_t: 0.0, bc: 0,
            pre_s: env_f("PRE_S", 25.0), start_lvl: env_f("START_LVL", 1.0) };
        g.reset(); g
    }
    fn d(&self) -> &'static Data { data() }

    // ---------------------------------------------------------------- lookup
    fn find(&self, id: u32) -> Option<(Cls, usize)> {
        if let Some(i) = self.heroes.iter().position(|u| u.id == id) { return Some((Cls::H, i)); }
        if let Some(i) = self.minions.iter().position(|u| u.id == id) { return Some((Cls::M, i)); }
        if let Some(i) = self.mons.iter().position(|u| u.id == id) { return Some((Cls::J, i)); }
        if let Some(i) = self.blds.iter().position(|u| u.id == id) { return Some((Cls::B, i)); }
        None
    }
    fn get(&self, id: u32) -> Option<&U> { if id == 0 { return None; } self.find(id).map(|(c, i)| match c { Cls::H => &self.heroes[i], Cls::M => &self.minions[i], Cls::J => &self.mons[i], Cls::B => &self.blds[i] }) }
    fn gm(&mut self, id: u32) -> Option<&mut U> { if id == 0 { return None; } match self.find(id) { Some((Cls::H, i)) => Some(&mut self.heroes[i]), Some((Cls::M, i)) => Some(&mut self.minions[i]), Some((Cls::J, i)) => Some(&mut self.mons[i]), Some((Cls::B, i)) => Some(&mut self.blds[i]), None => None } }
    fn src_of(&self, id: u32) -> Option<Src> { self.get(id).map(|u| Src { id: u.id, cls: u.cls_c(), team: u.team, dmg_mul: if u.cls == Cls::H { u.dmg_mul } else { 0.0 }, mpen: if u.cls == Cls::H { u.mpen } else { 0.0 } }) }
    fn pidx(&self, pid: u32) -> Option<usize> { self.players.iter().position(|p| p.id == pid) }
    fn to(&self, pid: u32, o: Value) { if let Some(i) = self.pidx(pid) { if let Some(out) = &self.players[i].out { let _ = out.try_send(Utf8Bytes::from(o.to_string())); } } }
    fn to_hero(&self, hero: u32, o: Value) { if let Some(h) = self.get(hero) { if let Some(p) = h.p { self.to(p, o); } } }

    // ---------------------------------------------------------------- setup
    fn reset(&mut self) {
        self.t = 0.0; self.phase = "lobby"; self.pre = self.pre_s; self.nid = 1; self.winner = -1; self.end_t = 0.0; self.tk = 0;
        self.minions.clear(); self.mons.clear(); self.blds.clear(); self.pj.clear(); self.zn.clear(); self.q.clear(); self.traps.clear(); self.bhs.clear(); self.camps.clear(); self.spawn_q.clear();
        self.wave = 0; self.next_wave = 20.0; self.kills = [0; 2]; self.drag = [0; 2]; self.dvs.clear(); self.dws.clear(); self.first_blood = false; self.msg = [vec![], vec![]]; self.vs = [vec![], vec![]]; self.gold_t = 0.0;
        let d = self.d();
        for team in 0..2i32 { for (k, ln, tier, x, z) in &d.bld_blue {
            let (x, z) = if team == 1 { (-x, -z) } else { (*x, *z) };
            let mut b = U::new(self.nid, Cls::B, team); self.nid += 1; b.kind = *k; b.bl_lane = *ln; b.tier = *tier; b.x = x; b.z = z; b.hp = if *k == b'i' { 2500.0 } else if *tier == 0 { 2800.0 } else if *tier == 1 { 3000.0 } else if *tier == 2 { 3200.0 } else { 2400.0 };
            b.maxhp = b.hp; b.ar = 45.0; b.mr = 45.0; b.r = if *k == b'i' { 3.0 } else { 2.6 }; self.blds.push(b);
        } }
        for team in 0..2i32 { let p = d.nex[team as usize]; let mut b = U::new(self.nid, Cls::B, team); self.nid += 1; b.kind = b'n'; b.bl_lane = 3; b.tier = 9; b.x = p[0]; b.z = p[1]; b.hp = 14000.0; b.maxhp = 14000.0; b.ar = 95.0; b.mr = 95.0; b.r = 4.5; self.blds.push(b); }
        for b in self.blds.iter_mut() { b.range = 16.0; b.dmg = if b.kind == b't' { 125.0 } else { 0.0 }; }
        for (i, (kind, x, z)) in d.camps.iter().enumerate() { let _ = i; self.camps.push(Camp { kind: kind.clone(), x: *x, z: *z, mons: vec![], resp_t: d.camp_first[kind] }); }
        // human heroes survive a reset; bots are rebuilt
        let humans: Vec<U> = self.heroes.iter().filter(|h| h.p.is_some()).cloned().collect();
        self.heroes = humans;
        for h in &self.heroes { if h.id >= self.nid { self.nid = h.id + 1; } }
        for team in 0..2i32 { for s in 0..5usize { if !self.heroes.iter().any(|h| h.team == team && h.slot == s) {
            let ch = (rnd01() * d.ch.len() as f64).floor() as usize; let h = self.mk_hero(team, s, ch); self.heroes.push(h);
        } } }
        for i in 0..self.heroes.len() { if self.heroes[i].p.is_some() { self.reset_hero(i); } }
        for i in 0..self.heroes.len() { if self.heroes[i].bot { self.reset_hero(i); } }
        self.ann("welcome", json!({}));
    }
    fn mk_hero(&mut self, team: i32, slot: usize, ch: usize) -> U {
        let mut h = U::new(self.nid, Cls::H, team); self.nid += 1; h.slot = slot; h.ch = ch; h.bot = true;
        h.lane = [1, 0, 2, 2, 0][slot];
        self.heroes.push(h); let i = self.heroes.len() - 1; self.reset_hero(i); let mut h = self.heroes.pop().unwrap();
        h.name = format!("{} (bot)", ["Nova", "Ember", "Zephyr", "Onyx", "Sage", "Rook", "Ivy", "Flux", "Dusk", "Vex"][(self.nid as usize + slot) % 10]);
        h
    }
    fn reset_hero(&mut self, i: usize) {
        let (t, gold, lvl) = (self.t, 500.0 + (self.t * 2.0).floor().min(2500.0), self.start_lvl as i32);
        let d = self.d();
        { let h = &mut self.heroes[i];
          h.lvl = lvl; h.xp = 0.0; h.gold = gold; h.items = vec![]; h.k = 0; h.d = 0; h.a = 0; h.cs = 0; h.dead = false; h.resp_t = 0.0; h.x = 0.0; h.z = 0.0; h.f = 0.0; h.path = vec![]; h.chase = 0; h.dir = None; h.dir_t = 0.0; h.atk_t = 0.0;
          h.cd = [0.0; 12]; h.stun = 0.0; h.root = 0.0; h.air = 0.0; h.bn = None; h.kb = None; h.ward_t = 0.0; h.fx = Fx::default(); h.slow = [0.0; 2]; h.haste = [0.0; 2]; h.sh = [0.0; 2]; h.rc = 0.0; h.buffs = vec![]; h.hit_by.clear();
          h.streak = 0; h.mk = 0; h.mk_t = 0.0; h.hz = false; h.hz_t = 0.0; h.pot = 0.0; h.rev = [0.0; 2]; h.dirty = true; h.stk = 0; h.tg = 0; let _ = t; }
        self.calc(i);
        let h = &mut self.heroes[i]; h.hp = h.maxhp; h.mp = h.maxmp;
        let f = d.fount[h.team as usize]; let a = h.slot as f64 * 1.26; let sgn = if h.team != 0 { -1.0 } else { 1.0 }; let k = 0.6 + h.slot as f64 * 0.12;
        h.x = f[0] + a.cos() * 5.0 * sgn * k; h.z = f[1] + a.sin() * 5.0 * sgn * k;
        h.f = if h.team != 0 { std::f64::consts::PI * 0.75 } else { -std::f64::consts::PI * 0.25 };
    }
    fn calc(&mut self, i: usize) {
        let d = self.d(); let t = self.t; let drag = self.drag;
        let h = &mut self.heroes[i]; let c = &d.ch[h.ch]; let l = (h.lvl - 1) as f64;
        let mut s = Stats::default(); let mut fx = Fx::default();
        for it in h.items.iter().flatten() {
            let st = &d.items[*it]; s.ap += st.st.ap; s.hp += st.st.hp; s.ar += st.st.ar; s.mr += st.st.mr; s.mp += st.st.mp; s.ms += st.st.ms; s.hpr += st.st.hpr; s.cdr += st.st.cdr; s.mpen += st.st.mpen; s.ap_pct += st.st.ap_pct; s.ad += st.st.ad;
            let f = &st.fx; fx.thorns += f.thorns; fx.ward += f.ward; fx.burn += f.burn; fx.chill += f.chill; fx.vamp += f.vamp; fx.surge += f.surge; fx.exec += f.exec; fx.combo += f.combo; fx.mref += f.mref; fx.lvamp += f.lvamp;
        }
        h.fx = fx;
        let dvb = h.buff("dv", t); let blue = h.buff("blue", t); let red = h.buff("red", t);
        let bonus_ap = if dvb { d.dv.buff_dmg } else { 0.0 }; let dm = 1.0 + 0.05 * drag[h.team as usize] as f64;
        h.maxhp = jsround((c.hp[0] + c.hp[1] * l + s.hp) * (1.0 + 0.03 * drag[h.team as usize] as f64));
        h.maxmp = jsround(c.mp[0] + c.mp[1] * l + s.mp);
        h.ap = jsround((s.ap + bonus_ap) * (1.0 + s.ap_pct));
        h.ad = (c.ad[0] + c.ad[1] * l + s.ad + if dvb { d.dv.buff_dmg } else { 0.0 }) * dm * if red { 1.12 } else { 1.0 };
        h.ar = c.ar[0] + c.ar[1] * l + s.ar; h.mr = c.mr[0] + c.mr[1] * l + s.mr; h.ms0 = c.ms + s.ms; h.hpr = 1.2 + l * 0.35 + s.hpr; h.mpr = 2.2 + l * 0.22 + if blue { 3.0 } else { 0.0 };
        h.cdr = (s.cdr + if blue { 0.1 } else { 0.0 }).min(0.4); h.mpen = s.mpen; h.dmg_mul = dm * if red { 1.1 } else { 1.0 };
        if h.hp > h.maxhp { h.hp = h.maxhp; } h.dirty = false;
    }

    // ---------------------------------------------------------------- vision
    fn prep_vision(&mut self) {
        self.vs[0].clear(); self.vs[1].clear();
        for h in &self.heroes { if !h.dead { self.vs[h.team as usize].push([h.x, h.z, 24.0]); } }
        for m in &self.minions { self.vs[m.team as usize].push([m.x, m.z, 17.0]); }
        for b in &self.blds { if b.alive { self.vs[b.team as usize].push([b.x, b.z, if b.kind == b't' { 20.0 } else { 16.0 }]); } }
    }
    fn reveal(&mut self, tgt: u32, src_team: i32) {
        let t = self.t; let Some(u) = self.gm(tgt) else { return };
        if u.team < 0 || u.team == src_team { return; }
        let st = src_team as usize; u.rev[st] = u.rev[st].max(t + REVEAL_SECS);
    }
    fn in_cover(b: &[f64; 4], x: f64, z: f64) -> bool { (x - b[0]).powi(2) + (z - b[1]).powi(2) < b[2] * b[2] }
    /// `rev` = Some(the unit's reveal timers) when a unit (not just a point) is being tested
    fn seen(&self, team: usize, x: f64, z: f64, rev: Option<&[f64; 2]>) -> bool {
        if let Some(r) = rev { if r[team] > self.t { return true; } }
        let mut ok = false;
        for s in &self.vs[team] { let d2 = (s[0] - x).powi(2) + (s[1] - z).powi(2); if d2 < s[2] * s[2] && (rev.is_none() || d2 < 2.25 || line_clear(s[0], s[1], x, z)) { ok = true; break; } }
        if !ok { return false; }
        if rev.is_some() { for b in &self.d().bushes { if Self::in_cover(b, x, z) {
            if !GROVE_SHARED_SIGHT { return false; }
            for s in &self.vs[team] { if Self::in_cover(b, s[0], s[1]) { return true; } }
            return false;
        } } }
        true
    }
    fn seen_u(&self, team: i32, u: &U) -> bool { self.seen(team as usize, u.x, u.z, Some(&u.rev)) }
    fn hide_state(&self, h: &U) -> i32 {
        for b in &self.d().bushes { if Self::in_cover(b, h.x, h.z) {
            let et = (1 - h.team) as usize;
            if h.rev[et] > self.t { return 2; }
            for v in &self.vs[et] { if GROVE_SHARED_SIGHT && Self::in_cover(b, v[0], v[1]) { return 2; } }
            return 1;
        } }
        0
    }

    // ---------------------------------------------------------------- events
    fn emit(&mut self, ev: Value, x: Option<f64>, z: Option<f64>, team: i32) {
        let all = ev.get("all").is_some();
        for t in 0..2usize {
            if all || team == t as i32 || x.is_none() || self.seen(t, x.unwrap(), z.unwrap(), None) { self.msg[t].push(ev.clone()); }
        }
    }
    fn emit_at(&mut self, ev: Value, x: f64, z: f64, team: i32) { self.emit(ev, Some(x), Some(z), team) }
    fn ann(&mut self, k: &str, extra: Value) {
        let mut o = json!({"k": "an", "a": k, "all": 1});
        if let Value::Object(m) = extra { for (a, b) in m { o[a] = b; } }
        self.emit(o, None, None, -1);
    }

    // ---------------------------------------------------------------- damage / death
    fn targetable(&self, b: &U) -> bool {
        if b.cls != Cls::B { return true; }
        if b.kind == b't' && b.tier > 0 && b.tier < 3 { let prev = self.blds.iter().find(|q| q.team == b.team && q.bl_lane == b.bl_lane && q.tier == b.tier - 1); return prev.map(|p| !p.alive).unwrap_or(true); }
        if b.kind == b't' && b.bl_lane == 3 { return self.blds.iter().any(|q| q.team == b.team && q.kind == b'i' && !q.alive); }
        if b.kind == b'i' { let prev = self.blds.iter().find(|q| q.team == b.team && q.bl_lane == b.bl_lane && q.tier == 2); return prev.map(|p| !p.alive).unwrap_or(true); }
        if b.kind == b'n' { return self.blds.iter().filter(|q| q.team == b.team && q.bl_lane == 3 && q.kind == b't' && q.alive).count() == 0; }
        true
    }
    fn deal_dmg(&mut self, src: Option<Src>, tgt_id: u32, amt: f64, ty: u8, noref: bool) -> f64 {
        let t = self.t;
        let (tgt_cls, tgt_team, tkind) = { let Some(tg) = self.get(tgt_id) else { return 0.0 }; if tg.dead || !tg.alive || tg.hp <= 0.0 { return 0.0; } if tg.cls == Cls::B && !self.targetable(tg) { return 0.0; } (tg.cls, tg.team, tg.kind) };
        if let Some(s) = src { if s.cls == b'h' && tgt_cls != Cls::B { self.reveal(tgt_id, s.team); } if s.cls == b'h' && tgt_team >= 0 { self.reveal(s.id, tgt_team); } }
        if tgt_cls == Cls::B && (tkind == b'i' || tkind == b't' || tkind == b'n') { self.gm(tgt_id).unwrap().last_hit = t; }
        let mut amt = amt;
        { let tg = self.get(tgt_id).unwrap();
          let mut res = if ty == b'm' { tg.mr } else if ty == b'p' { tg.ar } else { 0.0 };
          if ty == b'm' { if let Some(s) = src { if s.mpen > 0.0 { res *= 1.0 - s.mpen; } } }
          if tkind == b'n' && tg.cls == Cls::B && self.blds.iter().any(|q| q.team == tg.team && q.kind == b'i' && q.alive) { amt *= 0.65; }
          amt *= 100.0 / (100.0 + res.max(0.0));
          if let Some(s) = src { if s.dmg_mul > 0.0 { amt *= s.dmg_mul; } } }
        if tgt_cls == Cls::H {
            let tg = self.gm(tgt_id).unwrap();
            if tg.sh[0] > 0.0 && tg.sh[1] > t { let a = tg.sh[0].min(amt); tg.sh[0] -= a; amt -= a; }
            tg.rc = 0.0;
            if let Some(s) = src { if s.cls == b'h' { tg.hit_by.insert(s.id, t); } }
        }
        amt = amt.max(0.0); if amt <= 0.0 { return 0.0; }
        self.gm(tgt_id).unwrap().hp -= amt;
        if tgt_cls == Cls::J { if let Some(s) = src { if s.cls == b'h' {
            let (back, camp) = { let m = self.gm(tgt_id).unwrap(); m.hit = t; (m.back, m.camp) };
            if !back { self.gm(tgt_id).unwrap().tg = s.id; let ids = self.camps[camp].mons.clone(); for o in ids { if let Some(m) = self.gm(o) { if m.tg == 0 { m.tg = s.id; } } } }
        } } }
        { let tg = self.get(tgt_id).unwrap();
          if tgt_cls == Cls::H && tg.hp > 0.0 && tg.fx.ward > 0.0 && tg.hp < tg.maxhp * 0.3 && t > tg.ward_t {
              let (x, z, ap) = (tg.x, tg.z, tg.ap);
              let tg = self.gm(tgt_id).unwrap(); tg.ward_t = t + 45.0; tg.sh = [120.0 + ap * 0.5, t + 3.0];
              self.emit_at(json!({"k": "ifx", "f": "ward", "id": tgt_id, "x": r1(x), "z": r1(z)}), x, z, -1);
          } }
        if ty == b'p' && !noref { if let Some(s) = src { if s.cls != b'b' || true {
            let th = self.get(tgt_id).map(|tg| (tg.fx.thorns, tg.hp)).unwrap_or((0.0, 0.0));
            if th.0 > 0.0 && th.1 > 0.0 && matches!(s.cls, b'h' | b'm' | b'j') {
                if let Some((sx, sz, shp)) = self.get(s.id).map(|u| (u.x, u.z, u.hp)) { if shp > 0.0 {
                    let tsrc = self.src_of(tgt_id); self.deal_dmg(tsrc, s.id, amt * th.0, b'm', true);
                    self.emit_at(json!({"k": "ifx", "f": "thorn", "id": s.id, "x": r1(sx), "z": r1(sz)}), sx, sz, -1);
                } }
            }
        } } }
        if let Some(s) = src { if s.cls == b'h' && tgt_cls == Cls::H { if let Some(sh) = self.gm(s.id) { sh.hit_by.insert(tgt_id, t); } } }
        let (tx, tz, thp) = self.get(tgt_id).map(|u| (u.x, u.z, u.hp)).unwrap_or((0.0, 0.0, 0.0));
        self.emit_at(json!({"k": "dm", "id": tgt_id, "v": jsround(amt), "ty": if ty == b'm' { 1 } else if ty == b'p' { 0 } else { 2 }, "x": r1(tx), "z": r1(tz), "by": src.map(|s| s.id).unwrap_or(0)}), tx, tz, -1);
        if thp <= 0.0 && self.get(tgt_id).is_some() { self.kill(tgt_id, src); }
        amt
    }
    fn give(&mut self, hid: u32, g: f64, x: f64, z: f64) {
        let Some(h) = self.gm(hid) else { return }; if h.cls != Cls::H { return; } h.gold += g;
        self.to_hero(hid, json!({"t": "ev", "k": "gold", "v": jsround(g), "x": r1(x), "z": r1(z)}));
    }
    fn xp_to(&mut self, team: i32, x: f64, z: f64, xp: f64, near: f64) {
        let rs: Vec<u32> = self.heroes.iter().filter(|h| h.team == team && !h.dead && (h.x - x).hypot(h.z - z) < near).map(|h| h.id).collect(); if rs.is_empty() { return; }
        for id in &rs { self.add_xp(*id, xp / (rs.len() as f64).min(2.0) * if rs.len() > 1 { 1.1 } else { 1.0 }); }
    }
    fn add_xp(&mut self, hid: u32, xp: f64) {
        let Some(i) = self.heroes.iter().position(|h| h.id == hid) else { return };
        self.heroes[i].xp += xp;
        while self.heroes[i].lvl < 15 && self.heroes[i].xp >= need(self.heroes[i].lvl) {
            let n = need(self.heroes[i].lvl); self.heroes[i].xp -= n; self.heroes[i].lvl += 1;
            let o = self.heroes[i].maxhp; self.calc(i);
            let h = &mut self.heroes[i]; h.hp += h.maxhp - o; h.mp = (h.mp + 40.0).min(h.maxmp);
            let (id, lvl, x, z) = (h.id, h.lvl, h.x, h.z);
            self.emit_at(json!({"k": "lv", "id": id, "v": lvl, "x": r1(x), "z": r1(z)}), x, z, -1);
        }
    }
    fn kill(&mut self, uid: u32, src: Option<Src>) {
        let Some((cls, _)) = self.find(uid) else { return };
        if cls == Cls::H { return self.kill_hero(uid, src); }
        let killer = src.filter(|s| s.cls == b'h').map(|s| s.id); let st = src.map(|s| s.team).unwrap_or(-1);
        let d = self.d();
        let u = self.get(uid).unwrap().clone();
        if cls == Cls::B {
            { let b = self.gm(uid).unwrap(); b.alive = false; b.hp = 0.0; }
            let team = 1 - u.team;
            self.emit(json!({"k": "bd", "id": u.id, "kind": (u.kind as char).to_string(), "team": u.team, "lane": lane_name(u.bl_lane)}), None, None, -1);
            let hs: Vec<u32> = self.heroes.iter().filter(|h| h.team == team).map(|h| h.id).collect();
            for h in hs { let g = if Some(h) == killer { if u.kind == b't' { 250.0 } else { 50.0 } } else if u.kind == b't' { 70.0 } else { 20.0 }; self.give(h, g, u.x, u.z); }
            if u.kind == b'i' { self.gm(uid).unwrap().resp_t = 240.0; }
            if u.kind == b'n' { self.phase = "end"; self.winner = team; self.end_t = 22.0; self.ann("end", json!({"w": team})); self.send_score(true); }
            return;
        }
        if cls == Cls::M {
            self.minions.retain(|m| m.id != uid);
            if let Some(k) = killer { if let Some(kh) = self.gm(k) { kh.cs += 1; } let w = self.wave as f64; self.give(k, [20.0, 15.0, 50.0, 40.0][u.kd] * (1.0 + w * 0.015), u.x, u.z); }
            let w = self.wave as f64; self.xp_to(1 - u.team, u.x, u.z, [60.0, 45.0, 90.0, 90.0][u.kd] * (1.0 + w * 0.02), 32.0);
            return;
        }
        // jungle monster
        self.mons.retain(|m| m.id != uid);
        let c = u.camp; self.camps[c].mons.retain(|m| *m != uid);
        let md = &d.mons[u.mtype].1;
        if let Some(k) = killer { if let Some(kh) = self.gm(k) { kh.cs += 1; } self.give(k, md.gold, u.x, u.z); self.add_xp(k, md.xp); }
        if let (Some(buff), Some(k)) = (md.buff.as_deref(), killer) {
            if buff == "blue" || buff == "red" {
                let tt = self.t; let name: &'static str = if buff == "blue" { "blue" } else { "red" };
                let (kx, kz, kt) = { let kh = self.gm(k).unwrap(); kh.set_buff(name, tt + 120.0); kh.dirty = true; (kh.x, kh.z, kh.team) };
                self.emit_at(json!({"k": "buff", "id": k, "b": buff}), kx, kz, kt);
            }
            if buff == "dragon" && st >= 0 {
                let s = st as usize; self.drag[s] = (self.drag[s] + 1).min(4);
                let hs: Vec<u32> = self.heroes.iter().filter(|h| h.team == st).map(|h| h.id).collect();
                for h in hs { if let Some(hh) = self.gm(h) { hh.dirty = true; } if h != k { self.give(h, 50.0, u.x, u.z); } }
                let n = self.drag[s]; self.ann("dragon", json!({"w": st, "n": n}));
            }
            if buff == "drovalt" && st >= 0 {
                let hs: Vec<u32> = self.heroes.iter().filter(|h| h.team == st && h.id != k).map(|h| h.id).collect();
                for h in hs { self.give(h, 150.0, u.x, u.z); }
                self.start_drovalt(st);
            }
        }
        if self.camps[c].mons.is_empty() { self.camps[c].resp_t = d.camp_resp[&self.camps[c].kind]; }
    }
    fn kill_hero(&mut self, vid: u32, src: Option<Src>) {
        let t = self.t;
        let (vteam, vlvl, vstreak, vname, vx, vz) = { let v = self.gm(vid).unwrap(); v.dead = true; v.hp = 0.0; v.resp_t = clamp(5.0 + v.lvl as f64 * 2.4 + t / 60.0 * 0.5, 6.0, 50.0); v.d += 1; v.rc = 0.0; v.path = vec![]; v.chase = 0; v.dir = None; (v.team, v.lvl, v.streak, v.name.clone(), v.x, v.z) };
        let killer = src.filter(|s| s.cls == b'h').map(|s| s.id); let st = src.map(|s| s.team).unwrap_or(1 - vteam);
        let hit_by = self.get(vid).unwrap().hit_by.clone();
        let assists: Vec<u32> = self.heroes.iter().filter(|h| h.team == st && Some(h.id) != killer && hit_by.get(&h.id).map(|tt| t - tt < 10.0).unwrap_or(false)).map(|h| h.id).collect();
        let (mut first, shut) = (false, vstreak >= 3);
        let (mut kmk, mut ksp, mut kname) = (0, 0, String::new());
        if let Some(k) = killer {
            let (kteam, mk, streak, name) = { let kh = self.gm(k).unwrap(); kh.k += 1; kh.streak += 1; kh.mk = if t - kh.mk_t < 9.0 { kh.mk + 1 } else { 1 }; kh.mk_t = t; (kh.team, kh.mk, kh.streak, kh.name.clone()) };
            self.kills[kteam as usize] += 1; kmk = mk; ksp = streak; kname = name;
            if !self.first_blood { self.first_blood = true; first = true; }
            self.give(k, 300.0 + if shut { 150.0 } else { 0.0 } + vstreak as f64 * 20.0, vx, vz); self.add_xp(k, 100.0 + vlvl as f64 * 25.0);
            for a in &assists { if let Some(ah) = self.gm(*a) { ah.a += 1; } self.give(*a, 150.0, vx, vz); self.add_xp(*a, 60.0); }
        } else if st == 0 || st == 1 { self.kills[st as usize] += 1; }
        let kn = if killer.is_some() { kname } else { match src.map(|s| s.cls) { Some(b'm') => "Minions".into(), Some(b'd') => "Drovalt Dragon".into(), Some(b'b') => "Turret".into(), _ => "Monster".into() } };
        self.emit(json!({"k": "kill", "v": vid, "vn": vname, "vt": vteam, "kid": killer.unwrap_or(0), "kn": kn, "kt": st, "as": assists, "first": first, "shut": shut, "mk": kmk, "sp": ksp, "x": r1(vx), "z": r1(vz)}), None, None, -1);
        self.gm(vid).unwrap().streak = 0;
        if !self.heroes.iter().any(|h| h.team == vteam && !h.dead) { self.ann("ace", json!({"w": st})); }
    }

    // ---------------------------------------------------------------- helpers
    fn foes(&self, team: i32) -> Vec<u32> {
        let mut v: Vec<u32> = self.heroes.iter().filter(|h| h.team != team && !h.dead).map(|h| h.id).collect();
        v.extend(self.minions.iter().filter(|m| m.team != team).map(|m| m.id));
        v.extend(self.mons.iter().map(|m| m.id));
        v.extend(self.blds.iter().filter(|b| b.team != team && b.alive && self.targetable(b)).map(|b| b.id));
        v
    }
    fn all_units(&self) -> Vec<u32> { let mut v: Vec<u32> = self.heroes.iter().filter(|h| !h.dead).map(|h| h.id).collect(); v.extend(self.minions.iter().map(|m| m.id)); v.extend(self.mons.iter().map(|m| m.id)); v }
    fn knock(&mut self, e: u32, ox: f64, oz: f64, dist: f64) {
        let Some(u) = self.gm(e) else { return }; let (mut dx, mut dz) = (u.x - ox, u.z - oz); let l = { let h = dx.hypot(dz); if h != 0.0 { h } else { 1.0 } }; dx /= l; dz /= l;
        if u.cls == Cls::B { return; } u.kb = Some(Kb { dx, dz, left: dist }); if u.cls == Cls::H { u.path = vec![]; }
    }
    fn step_kb(u: &mut U, dt: f64) { let k = u.kb.unwrap(); let st = k.left.min(32.0 * dt); let ok = u.mv(k.dx, k.dz, st); let left = k.left - st; u.kb = if left <= 0.01 || !ok { None } else { Some(Kb { left, ..k }) }; }
    fn heal(&mut self, id: u32, v: f64) {
        let Some(a) = self.gm(id) else { return }; let v = v.min(a.maxhp - a.hp); if v <= 0.0 { return; } a.hp += v; let (x, z, team) = (a.x, a.z, a.team);
        self.emit_at(json!({"k": "hl", "id": id, "v": jsround(v), "x": r1(x), "z": r1(z)}), x, z, team);
    }
    fn apply_area(&mut self, h: u32, x: f64, z: f64, eff: &Eff, dmg: f64) {
        if !eff.has_dmg { return; }
        let Some(team) = self.get(h).map(|u| u.team) else { return };
        for e in self.foes(team) { let Some(u) = self.get(e) else { continue };
            let hit = if u.cls == Cls::B { (u.x - x).hypot(u.z - z) < eff.r + u.r } else { (u.x - x).hypot(u.z - z) < eff.r + u.rad_of() };
            if hit { self.hit_effects(h, e, eff, dmg, Some((x, z))); } }
    }
    fn hit_effects(&mut self, h: u32, e: u32, ab: &Eff, dmg: f64, org: Option<(f64, f64)>) {
        let t = self.t;
        let Some(hu) = self.get(h) else { return }; let (fx, hap, hx, hz, hteam) = (hu.fx, hu.ap, hu.x, hu.z, hu.team);
        let Some(eu) = self.get(e) else { return };
        let mut d = dmg; let mut tag: Option<&str> = None;
        if eu.maxhp > 0.0 && fx.exec > 0.0 && eu.hp / eu.maxhp < 0.35 && d > 0.0 { d *= 1.0 + fx.exec; tag = Some("exec"); }
        if fx.combo > 0.0 && d > 0.0 && (eu.stun > t || eu.slow[1] > t || eu.root > t) { d *= 1.0 + fx.combo; tag = Some("combo"); }
        let hsrc = self.src_of(h);
        let dealt = if d > 0.0 { self.deal_dmg(hsrc, e, d, ab.ty, false) } else { 0.0 };
        let Some(eu) = self.get(e) else { return }; let (ex, ez, ecls) = (eu.x, eu.z, eu.cls);
        if let Some(tg) = tag { if dealt > 0.0 { self.emit_at(json!({"k": "ifx", "f": tg, "id": e, "x": r1(ex), "z": r1(ez)}), ex, ez, -1); } }
        if dealt > 0.0 && fx.vamp > 0.0 { self.heal(h, dealt * fx.vamp * if ecls == Cls::H { 1.0 } else { 0.33 }); self.emit_at(json!({"k": "ifx", "f": "vamp", "id": h, "x": r1(hx), "z": r1(hz)}), hx, hz, -1); }
        let Some(eu) = self.get(e) else { return }; if eu.hp <= 0.0 || eu.dead { return; }
        let hero = eu.cls == Cls::H;
        if let Some(s) = ab.slow { if hero { self.gm(e).unwrap().slow = [s[0], t + s[1]]; } }
        if fx.chill > 0.0 && hero { let eu = self.get(e).unwrap(); if !(eu.slow[1] > t && eu.slow[0] >= 20.0) { self.gm(e).unwrap().slow = [20.0, t + 1.5]; self.emit_at(json!({"k": "ifx", "f": "chill", "id": e, "x": r1(ex), "z": r1(ez)}), ex, ez, -1); } }
        if ab.stun > 0.0 { let eu = self.gm(e).unwrap(); eu.stun = eu.stun.max(t + if hero { ab.stun } else { ab.stun * 0.6 }); }
        if ab.root > 0.0 { let eu = self.gm(e).unwrap(); eu.root = eu.root.max(t + ab.root); }
        if fx.burn > 0.0 && d > 0.0 { self.gm(e).unwrap().bn = Some(Bn { dmg: fx.burn + hap * 0.03, until: t + 3.0, src: h, acc: 0.0 }); self.emit_at(json!({"k": "ifx", "f": "burn", "id": e, "x": r1(ex), "z": r1(ez)}), ex, ez, -1); }
        if ab.kb > 0.0 { let (ox, oz) = org.unwrap_or((hx, hz)); self.knock(e, ox, oz, ab.kb); }
        let _ = hteam;
    }

    // ---------------------------------------------------------------- spells
    fn cast(&mut self, hid: u32, i: i32, ax: f64, az: f64) {
        let d = self.d(); let t = self.t;
        let Some(hu) = self.get(hid) else { return };
        if hu.dead || hu.stun > t || i < 0 || i as usize >= d.spells.len() || self.phase != "play" { return; }
        let i = i as usize; let ab = &d.spells[i];
        if hu.cd[i] > t || hu.mp < ab.mp { return; }
        if (hu.lvl as f64) < ab.lv() { self.to_hero(hid, json!({"t": "ev", "k": "msg", "s": format!("{} unlocks at level {}", ab.n, ab.lv())})); return; }
        let (hx, hz, hteam, hap, hf) = (hu.x, hu.z, hu.team, hu.ap, hu.f);
        let (mut dx, mut dz) = (ax - hx, az - hz); let mut dl = dx.hypot(dz); if dl < 0.01 { dx = hf.cos(); dz = hf.sin(); dl = 1.0; }
        dx /= dl; dz /= dl; let l = (hu.lvl - 1) as f64; let fxs = hu.fx;
        let dmg = match ab.dmg { Some(dd) => dd[0] + dd[1] * l + ab.ap * hap, None => 0.0 };
        { let h = self.gm(hid).unwrap(); h.mp -= ab.mp; if fxs.mref > 0.0 { h.mp = (h.mp + ab.mp * fxs.mref).min(h.maxmp); }
          h.cd[i] = t + ab.cd * (1.0 - h.cdr); h.rc = 0.0; h.f = dz.atan2(dx); }
        if fxs.surge > 0.0 { let h = self.gm(hid).unwrap(); h.haste = [if h.haste[1] > t { h.haste[0] } else { 0.0 }.max(25.0), t + 1.5]; self.emit_at(json!({"k": "ifx", "f": "surge", "id": hid, "x": r1(hx), "z": r1(hz)}), hx, hz, -1); }
        let (ch, skin) = { let h = self.get(hid).unwrap(); (h.ch, h.skin) };
        let mut fx = json!({"k": "cast", "sk": skin, "id": hid, "i": i, "c": ch, "x": r1(hx), "z": r1(hz), "dx": r1(dx), "dz": r1(dz)});
        match ab.k {
            Ak::Line => {
                let n = if ab.cnt > 0.0 { ab.cnt as i32 } else { 1 }; let sp = ab.spread;
                for q in 0..n { let a = dz.atan2(dx) + (q as f64 - (n - 1) as f64 / 2.0) * sp; let (ddx, ddz) = (a.cos(), a.sin());
                    let id = self.nid; self.nid += 1;
                    self.pj.push(Pjr { id, team: hteam, o: hid, x: hx + ddx * 1.5, z: hz + ddz * 1.5, dx: ddx, dz: ddz, spd: ab.spd, left: ab.rng, w: ab.w, dmg, ab: i, hit: vec![], c: ch, i, ox: hx, oz: hz, wait: ab.chg, beam: false, life: 0.0, eb: false }); }
            }
            Ak::Circle => {
                let r = dl.min(ab.rng); let (x, z) = (hx + dx * r, hz + dz * r); fx["ax"] = json!(r1(x)); fx["az"] = json!(r1(z)); fx["r"] = json!(ab.r); fx["delay"] = json!(ab.delay);
                let id = self.nid; self.nid += 1;
                self.zn.push(Zone { id, team: hteam, o: hid, x, z, r: ab.r, t: ab.delay, dmg, eff: Eff::of(ab), spell: i as i32, col: ab.col, echo_k: ab.echo, is_echo: false });
            }
            Ak::Trap => {
                let r = dl.min(ab.rng); let (x, z) = (hx + dx * r, hz + dz * r); fx["ax"] = json!(r1(x)); fx["az"] = json!(r1(z)); fx["r"] = json!(ab.r);
                if self.traps.iter().filter(|tr| tr.o == hid).count() >= 3 { if let Some(p) = self.traps.iter().position(|tr| tr.o == hid) { self.traps.remove(p); } }
                let id = self.nid; self.nid += 1;
                self.traps.push(Trap { id, team: hteam, o: hid, x, z, r: ab.r, arm: t + ab.arm, until: t + ab.life, dmg, ab: i });
            }
            Ak::Bh => {
                let r = dl.min(ab.rng); let (x, z) = (hx + dx * r, hz + dz * r); fx["ax"] = json!(r1(x)); fx["az"] = json!(r1(z)); fx["r"] = json!(ab.r);
                let id = self.nid; self.nid += 1;
                self.bhs.push(Bhole { id, team: hteam, o: hid, x, z, r: ab.r, core: ab.core, t0: t, until: t + ab.life + 1.2, life: ab.life, e_d: ab.d_edge[0] + ab.d_edge[1] * l + ab.ap * hap, c_d: ab.d_core[0] + ab.d_core[1] * l + ab.ap * hap, p_e: ab.pct_e, p_c: ab.pct_c, acc: 0.0 });
            }
            Ak::Flash => {
                let mut dd = 0.0; while dd < ab.dist && !blocked_at(hx + dx * (dd + 0.6), hz + dz * (dd + 0.6)) { dd += 0.6; }
                fx["fx"] = json!(r1(hx)); fx["fz"] = json!(r1(hz));
                let (nx, nz) = { let h = self.gm(hid).unwrap(); h.x += dx * dd; h.z += dz * dd; h.path = vec![]; h.chase = 0; (h.x, h.z) };
                fx["ax"] = json!(r1(nx)); fx["az"] = json!(r1(nz));
                if let Some(ln) = &ab.land {
                    let e = Eff { has_dmg: true, r: ln.r, ty: b'm', slow: ln.slow, stun: 0.0, root: 0.0, kb: ln.kb };
                    self.apply_area(hid, nx, nz, &e, ln.dmg[0] + ln.dmg[1] * l + ln.ap * hap);
                    self.emit_at(json!({"k": "trg", "x": r1(nx), "z": r1(nz), "r": ln.r, "c": ab.col}), nx, nz, -1);
                }
            }
            Ak::Shield => {
                let sv = ab.sh[0] + ab.sh[1] * l + ab.ap * hap; { let h = self.gm(hid).unwrap(); h.sh = [sv, t + ab.dur]; }
                if ab.share > 0.0 {
                    let allies: Vec<u32> = self.heroes.iter().filter(|a| a.id != hid && a.team == hteam && !a.dead && (a.x - hx).hypot(a.z - hz) < ab.share && !(a.sh[1] > t && a.sh[0] >= sv * 0.55)).map(|a| a.id).collect();
                    for a in allies { let au = self.gm(a).unwrap(); au.sh = [sv * 0.55, t + ab.dur]; au.dirty = true; }
                    self.emit_at(json!({"k": "trg", "x": r1(hx), "z": r1(hz), "r": ab.share, "c": ab.col}), hx, hz, -1);
                }
            }
        }
        let (fxp, fzp) = { let h = self.get(hid).unwrap(); (h.x, h.z) };
        self.emit_at(fx, fxp, fzp, hteam);
    }

    // ---------------------------------------------------------------- minions / jungle
    fn spawn_wave(&mut self) {
        self.wave += 1; let w = self.wave; let cannon = w % 3 == 0;
        for team in 0..2i32 { for ln in 0..3usize {
            let mut list = vec![0usize, 0, 0, 1, 1, 1]; if cannon { list.insert(3, 2); }
            let sup = self.blds.iter().any(|b| b.team == 1 - team && b.kind == b'i' && b.bl_lane == ln && !b.alive); if sup { list.push(3); }
            for (i, kd) in list.into_iter().enumerate() { self.spawn_q.push(SpawnQ { t: self.t + i as f64 * 0.7, team, ln, kd }); }
        } }
        if w == 1 { self.ann("minions", json!({})); }
    }
    fn mk_minion(&mut self, team: i32, ln: usize, kd: usize) {
        let mut path = self.d().lanes[ln].clone(); if team != 0 { path.reverse(); }
        let sc = 1.0 + self.wave as f64 * 0.03; let hp = [480.0, 300.0, 830.0, 1050.0][kd] * sc;
        let mut m = U::new(self.nid, Cls::M, team); self.nid += 1;
        m.kd = kd; m.ln = ln; m.x = path[0][0] + rnd(-2.0, 2.0); m.z = path[0][1] + rnd(-2.0, 2.0); m.mpath = path; m.wp = 1; m.hp = hp; m.maxhp = hp;
        m.dmg = [14.0, 22.0, 42.0, 55.0][kd] * sc; m.range = [2.6, 10.0, 11.0, 4.0][kd]; m.ar = [8.0, 0.0, 14.0, 25.0][kd] + self.wave as f64 * 0.5; m.mr = [0.0, 0.0, 0.0, 20.0][kd]; m.spd = 5.2;
        m.rad = 0.9 + if kd >= 2 { 0.5 } else { 0.0 };
        self.minions.push(m);
    }
    fn spawn_camp(&mut self, ci: usize) {
        let d = self.d(); let kind = self.camps[ci].kind.clone(); let (cx, cz) = (self.camps[ci].x, self.camps[ci].z);
        self.camps[ci].mons.clear();
        for (ty, ox, oz) in &d.camp_comp[&kind] {
            let md = &d.mons[*ty].1; let hps = 1.0 + self.t / 1800.0; let drv = kind == "drovalt";
            let mut m = U::new(self.nid, Cls::J, -1); self.nid += 1;
            m.mtype = *ty; m.camp = ci; m.x = cx + ox; m.z = cz + oz; m.hx = m.x; m.hz0 = m.z; m.hp = md.hp * hps; m.maxhp = m.hp; m.dmg = md.dmg; m.range = md.range + if drv { 3.0 } else { 0.0 }; m.rate = md.rate; m.rad = md.rad; m.spd = md.spd;
            m.ar = if drv { 60.0 } else { 20.0 }; m.mr = m.ar; m.f = rnd01() * 6.0;
            self.camps[ci].mons.push(m.id); self.mons.push(m);
        }
    }

    // ---------------------------------------------------------------- main tick
    fn tick(&mut self, dt: f64) {
        self.tk += 1; self.clk += dt;
        if self.phase == "end" { self.end_t -= dt; if self.end_t <= 0.0 { self.reset(); } for i in 0..self.heroes.len() { if !self.heroes[i].dead { self.regen_base(i, dt); } } return; }
        if self.phase == "lobby" {
            self.pre -= dt; if self.pre <= 0.0 { self.phase = "play"; self.ann("start", json!({})); }
            for i in 0..self.heroes.len() { if !self.heroes[i].bot { let id = self.heroes[i].id; self.tick_hero(id, dt); } else if !self.heroes[i].dead { self.regen_base(i, dt); } }
            return;
        }
        self.t += dt; let t = self.t;
        self.prep_vision();
        self.gold_t += dt; if self.gold_t >= 1.0 { self.gold_t -= 1.0; for h in self.heroes.iter_mut() { if !h.dead { h.gold += 2.2; } } }
        if t >= self.next_wave { self.next_wave += 30.0; self.spawn_wave(); }
        for i in (0..self.spawn_q.len()).rev() { if self.spawn_q[i].t <= t { let s = self.spawn_q.remove(i); self.mk_minion(s.team, s.ln, s.kd); } }
        for ci in 0..self.camps.len() { if self.camps[ci].mons.is_empty() { self.camps[ci].resp_t -= dt; if self.camps[ci].resp_t <= 0.0 { self.spawn_camp(ci); } } }
        for b in self.blds.iter_mut() { if b.kind == b'n' && b.alive && b.hp < b.maxhp && t - b.last_hit > 8.0 { b.hp = (b.hp + 60.0 * dt).min(b.maxhp); } }
        for b in self.blds.iter_mut() { if b.kind == b'i' && !b.alive { b.resp_t -= dt; if b.resp_t <= 0.0 { b.alive = true; b.hp = b.maxhp; } } }
        let hids: Vec<u32> = self.heroes.iter().map(|h| h.id).collect(); for id in hids { self.tick_hero(id, dt); }
        let mids: Vec<u32> = self.minions.iter().map(|m| m.id).collect(); for id in mids { self.tick_minion(id, dt); }
        let jids: Vec<u32> = self.mons.iter().map(|m| m.id).collect(); for id in jids { self.tick_mon(id, dt); }
        let bids: Vec<u32> = self.blds.iter().filter(|b| b.kind == b't' && b.alive).map(|b| b.id).collect(); for id in bids { self.tick_turret(id, dt); }
        self.tick_proj(dt); self.tick_traps(dt); self.tick_drovalt(dt);
        for i in (0..self.zn.len()).rev() {
            self.zn[i].t -= dt; if self.zn[i].t > 0.0 { continue; }
            let z = self.zn.remove(i);
            self.apply_area(z.o, z.x, z.z, &z.eff, z.dmg);
            if z.is_echo { self.emit_at(json!({"k": "trg", "x": r1(z.x), "z": r1(z.z), "r": z.r, "c": z.col}), z.x, z.z, -1); }
            else if z.echo_k > 0.0 {
                let id = self.nid; self.nid += 1;
                let eff = Eff { stun: 0.0, kb: 0.0, slow: None, ..z.eff.clone() };
                self.zn.push(Zone { id, team: z.team, o: z.o, x: z.x, z: z.z, r: z.r * 1.3, t: 0.9, dmg: z.dmg * z.echo_k, eff, spell: -1, col: z.col, echo_k: 0.0, is_echo: true });
            }
        }
        // nexus fountains punish intruders
        for team in 0..2i32 { let f = self.d().fount[team as usize]; let fr = self.d().fr;
            let ids: Vec<u32> = self.heroes.iter().filter(|h| !h.dead && h.team != team && (h.x - f[0]).hypot(h.z - f[1]) < fr - 2.0).map(|h| h.id).collect();
            for id in ids { self.deal_dmg(None, id, 500.0 * dt, b't', false); } }
    }

    // ---------------------------------------------------------------- Drovalt Dragon
    fn start_drovalt(&mut self, team: i32) { let f = self.d().fount[team as usize]; let id = self.nid; self.nid += 1; self.dvs.push(Dragon { id, team, t0: self.t, x: f[0], z: f[1], n: 0 }); self.ann("drovalt", json!({"w": team})); }
    fn tick_drovalt(&mut self, dt: f64) {
        if self.dvs.is_empty() && self.dws.is_empty() { return; }
        let t = self.t; let dv = &self.d().dv;
        for i in (0..self.dvs.len()).rev() {
            let el = t - self.dvs[i].t0;
            if self.dvs[i].n < 3 && el >= dv.t[self.dvs[i].n] {
                self.dvs[i].n += 1; let (n, team, x, z, id) = (self.dvs[i].n, self.dvs[i].team, self.dvs[i].x, self.dvs[i].z, self.dvs[i].id);
                let wid = self.nid; self.nid += 1; let _ = wid;
                self.dws.push(Wave { kind: n, team, x, z, r: 0.0, delay: dv.windup });
                self.emit(json!({"k": "dvf", "id": id, "n": n, "team": team, "x": x, "z": z, "all": 1}), None, None, -1);
            }
            if self.dvs[i].n >= 3 && el > dv.t[2] + dv.windup + dv.stay { self.dvs.remove(i); }
        }
        for i in (0..self.dws.len()).rev() {
            if self.dws[i].delay > 0.0 { self.dws[i].delay -= dt; continue; }
            let r0 = self.dws[i].r; self.dws[i].r += dv.speed * dt; let (kind, team, x, z, r) = (self.dws[i].kind, self.dws[i].team, self.dws[i].x, self.dws[i].z, self.dws[i].r);
            self.wave_hit(kind, team, x, z, r0, r);
            if r > dv.reach { self.dws.remove(i); }
        }
    }
    fn wave_hit(&mut self, kind: usize, team: i32, wx: f64, wz: f64, r0: f64, r1_: f64) {
        let t = self.t; let dv = &self.d().dv; let src = Src { id: 0, cls: b'd', team, dmg_mul: 0.0, mpen: 0.0 };
        let ring = |u: &U| { let d = (u.x - wx).hypot(u.z - wz); d >= r0 && d < r1_ };
        let mut ids: Vec<u32> = self.heroes.iter().map(|h| h.id).collect(); ids.extend(self.minions.iter().map(|m| m.id));
        if kind == 2 {
            for id in ids { let Some(u) = self.get(id) else { continue }; if u.team != team || u.dead || u.hp <= 0.0 || !ring(u) { continue; }
                let heal = (u.maxhp - u.hp) * 0.3; let (x, z, cls) = (u.x, u.z, u.cls);
                let u = self.gm(id).unwrap(); u.hp = (u.hp + heal).min(u.maxhp); if cls == Cls::H { u.mp = (u.mp + (u.maxmp - u.mp) * 0.2).min(u.maxmp); }
                self.emit_at(json!({"k": "dvh", "id": id, "v": jsround(heal), "x": r1(x), "z": r1(z)}), x, z, team); }
            return;
        }
        let pct = if kind == 1 { 0.1 } else { 0.3 };
        for id in ids {
            let Some(u) = self.get(id) else { continue }; if u.dead || u.hp <= 0.0 || !ring(u) { continue; }
            let (x, z, cls, hp, maxhp, uteam) = (u.x, u.z, u.cls, u.hp, u.maxhp, u.team);
            if uteam == team {
                if kind == 3 { let uu = self.gm(id).unwrap(); if cls == Cls::H { uu.set_buff("dv", t + dv.buff_dur); uu.dirty = true; } else { uu.dv = t + dv.buff_dur; }
                    self.emit_at(json!({"k": "dvb", "id": id, "x": r1(x), "z": r1(z)}), x, z, team); }
                continue;
            }
            if kind == 3 && hp <= maxhp * 0.3 {
                if cls == Cls::H { self.gm(id).unwrap().sh = [0.0, 0.0]; }
                self.emit_at(json!({"k": "ifx", "f": "exec", "id": id, "x": r1(x), "z": r1(z)}), x, z, -1);
                self.deal_dmg(Some(src), id, hp + 1.0, b't', false); continue;
            }
            self.deal_dmg(Some(src), id, hp * pct, b't', false);
        }
    }
    fn regen_base(&mut self, i: usize, dt: f64) {
        let d = self.d(); let f = d.fount[self.heroes[i].team as usize];
        let (hx, hz, team, id) = { let h = &self.heroes[i]; (h.x, h.z, h.team, h.id) };
        let in_b = (hx - f[0]).hypot(hz - f[1]) < d.fr;
        let h = &mut self.heroes[i];
        if in_b && (h.hp < h.maxhp || h.mp < h.maxmp) {
            h.hz_t -= dt; h.hz = true;
            if h.hz_t <= 0.0 { h.hz_t = 1.0; h.hp = (h.hp + h.maxhp * 0.1).min(h.maxhp); h.mp = (h.mp + h.maxmp * 0.1).min(h.maxmp); self.emit_at(json!({"k": "hz", "id": id, "x": r1(hx), "z": r1(hz)}), hx, hz, team); }
        } else { h.hz = false; if !in_b { h.hz_t = 0.0; } }
    }
    fn tick_hero(&mut self, id: u32, dt: f64) {
        let t = self.t; let d = self.d();
        let Some(i) = self.heroes.iter().position(|h| h.id == id) else { return };
        if self.heroes[i].dead {
            self.heroes[i].resp_t -= dt;
            if self.heroes[i].resp_t <= 0.0 {
                let f = d.fount[self.heroes[i].team as usize];
                { let h = &mut self.heroes[i]; h.dead = false; h.x = f[0] + rnd(-4.0, 4.0); h.z = f[1] + rnd(-4.0, 4.0); }
                self.calc(i);
                let h = &mut self.heroes[i]; h.hp = h.maxhp; h.mp = h.maxmp; h.stun = 0.0; h.root = 0.0; h.air = 0.0; h.bn = None; h.kb = None; h.slow = [0.0; 2]; h.sh = [0.0; 2]; h.hit_by.clear();
                let (x, z, team) = (h.x, h.z, h.team);
                self.emit_at(json!({"k": "resp", "id": id, "x": r1(x), "z": r1(z)}), x, z, team);
            }
            return;
        }
        if self.heroes[i].dirty { self.calc(i); }
        { let h = &mut self.heroes[i];
          if blocked_at(h.x, h.z) { if let Some(c) = nearest_free(cell_of(h.x), cell_of(h.z)) { h.x = c.0 as f64 * CS - GO + 1.0; h.z = c.1 as f64 * CS - GO + 1.0; h.path = vec![]; h.kb = None; } }
          h.hp = (h.hp + h.hpr * dt).min(h.maxhp); h.mp = (h.mp + h.mpr * dt).min(h.maxmp);
          if h.pot > t { h.hp = (h.hp + 120.0 / 6.0 * dt).min(h.maxhp); } }
        self.regen_base(i, dt);
        for b in ["blue", "red", "dv"] { let h = &mut self.heroes[i]; if let Some(p) = h.buffs.iter().position(|x| x.0 == b && x.1 <= t) { h.buffs.remove(p); h.dirty = true; } }
        if self.heroes[i].rc > 0.0 {
            self.heroes[i].rc -= dt;
            if self.heroes[i].rc <= 0.0 {
                let (x, z, team) = { let h = &mut self.heroes[i]; h.rc = 0.0; (h.x, h.z, h.team) };
                let f = d.fount[team as usize]; self.emit_at(json!({"k": "tp", "id": id, "x": r1(x), "z": r1(z)}), x, z, team);
                { let h = &mut self.heroes[i]; h.x = f[0] + rnd(-3.0, 3.0); h.z = f[1] + rnd(-3.0, 3.0); h.path = vec![]; h.chase = 0; }
                let (x, z) = (self.heroes[i].x, self.heroes[i].z); self.emit_at(json!({"k": "tp", "id": id, "x": r1(x), "z": r1(z)}), x, z, team);
            }
        }
        if self.heroes[i].bot { self.bot_ai(id, dt); }
        let h = &mut self.heroes[i]; h.atk_t = (h.atk_t - dt).max(0.0);
        if h.kb.is_some() { Self::step_kb(h, dt); return; }
        if h.stun > t || h.root > t { return; }
        let ms = (h.ms0 + if h.haste[1] > t { h.ms0 * h.haste[0] / 100.0 } else { 0.0 }) * if h.slow[1] > t { 1.0 - h.slow[0] / 100.0 } else { 1.0 };
        if let Some(dir) = h.dir { if self.clk - h.dir_t < 0.8 && (dir[0] != 0.0 || dir[1] != 0.0) {
            let l = { let v = dir[0].hypot(dir[1]); if v != 0.0 { v } else { 1.0 } }; let (dx, dz) = (dir[0] / l, dir[1] / l);
            h.rc = 0.0; h.f = dz.atan2(dx); h.chase = 0; h.path = vec![]; h.mv(dx, dz, ms * dt); return;
        } }
        if h.chase != 0 {
            let cid = h.chase; let (hx, hz, hteam, hch) = (h.x, h.z, h.team, h.ch);
            let e = self.get(cid).cloned();
            let valid = match &e { Some(e) => !(e.dead || !e.alive || e.hp <= 0.0 || (e.cls == Cls::B && !self.targetable(e)) || (e.team == hteam && e.team >= 0) || (e.cls == Cls::H && !self.seen_u(hteam, e))), None => false };
            if !valid { self.heroes[i].chase = 0; }
            else {
                let e = e.unwrap(); let rng = d.ch[hch].rng + e.rad_of(); let dd = (e.x - hx).hypot(e.z - hz);
                self.heroes[i].f = (e.z - hz).atan2(e.x - hx);
                if dd <= rng { self.heroes[i].path = vec![]; if self.heroes[i].atk_t <= 0.0 { self.basic_attack(id, cid); } }
                else {
                    self.heroes[i].rc = 0.0;
                    if self.heroes[i].path.is_empty() || t - self.heroes[i].path_t > 0.4 { self.heroes[i].path = find_path(hx, hz, e.x, e.z); self.heroes[i].path_t = t; }
                    Self::follow(&mut self.heroes[i], ms, dt);
                }
                return;
            }
        }
        let h = &mut self.heroes[i]; if !h.path.is_empty() { h.rc = 0.0; Self::follow(h, ms, dt); }
    }
    fn follow(h: &mut U, ms: f64, dt: f64) {
        let mut left = ms * dt;
        while left > 0.0 && !h.path.is_empty() {
            let [px, pz] = h.path[0]; let d = (px - h.x).hypot(pz - h.z);
            if d < 0.15 { h.path.remove(0); continue; }
            let s = d.min(left); h.f = (pz - h.z).atan2(px - h.x);
            if !h.mv((px - h.x) / d, (pz - h.z) / d, s) { h.path = vec![]; break; }
            left -= s; if s >= d - 0.01 { h.path.remove(0); }
        }
    }
    fn basic_attack(&mut self, hid: u32, eid: u32) {
        let d = self.d(); let t = self.t;
        let (c, hx, hz, hteam, dmg) = { let h = self.get(hid).unwrap(); let c = &d.ch[h.ch]; (c, h.x, h.z, h.team, h.ad + h.ap * 0.1 + if h.haste[1] > t && h.ch == 2 { h.ad * 0.25 } else { 0.0 }) };
        let (ex, ez) = { let e = self.get(eid).unwrap(); (e.x, e.z) };
        { let h = self.gm(hid).unwrap(); h.atk_t = c.ai; h.rc = 0.0; }
        let dist = (ex - hx).hypot(ez - hz); let delay = if c.ps > 0.0 { dist / c.ps } else { 0.12 };
        let chn = self.get(hid).unwrap().ch;
        self.emit_at(json!({"k": "at", "a": hid, "b": eid, "ps": c.ps, "c": chn, "x": r1(hx), "z": r1(hz)}), hx, hz, hteam);
        let src = self.src_of(hid).unwrap();
        self.q.push(Dq { t: t + delay, src, tgt: eid, dmg, kind: DqKind::Basic });
    }
    fn run_dq(&mut self, f: Dq) {
        match f.kind {
            DqKind::Basic => { let ok = self.get(f.tgt).map(|e| !e.dead && e.hp > 0.0 && e.alive).unwrap_or(false);
                if ok { let dd = self.deal_dmg(Some(f.src), f.tgt, f.dmg, b'p', false); let lv = self.get(f.src.id).map(|h| h.fx.lvamp).unwrap_or(0.0); if dd > 0.0 && lv > 0.0 { self.heal(f.src.id, dd * lv); } } }
            DqKind::Plain => { let ok = self.get(f.tgt).map(|e| e.hp > 0.0 && !e.dead && e.alive).unwrap_or(false); if ok { self.deal_dmg(Some(f.src), f.tgt, f.dmg, b'p', false); } }
            DqKind::Turret(b) => { let ok = self.get(f.tgt).map(|e| e.hp > 0.0 && !e.dead).unwrap_or(false) && self.get(b).map(|b| b.alive).unwrap_or(false); if ok { self.deal_dmg(Some(f.src), f.tgt, f.dmg, b'p', false); } }
        }
    }
    fn tick_proj(&mut self, dt: f64) {
        let d = self.d();
        for i in (0..self.q.len()).rev() { if i < self.q.len() && self.q[i].t <= self.t { let f = self.q.remove(i); self.run_dq(f); } }
        let mut i = self.pj.len();
        while i > 0 {
            i -= 1; if i >= self.pj.len() { continue; }
            let ab = &d.spells[self.pj[i].ab];
            if self.pj[i].wait > 0.0 { self.pj[i].wait -= dt; if self.pj[i].wait > 0.0 { continue; } if ab.beam > 0.0 { self.pj[i].beam = true; self.pj[i].life = 0.9; } }
            let (pteam, po, px, pz, pdx, pdz, pw, pdmg, pcol, pox, poz) = { let p = &self.pj[i]; (p.team, p.o, p.x, p.z, p.dx, p.dz, p.w, p.dmg, ab.col, p.ox, p.oz) };
            if self.pj[i].beam {
                let (ex, ez) = (px + pdx * ab.rng, pz + pdz * ab.rng);
                for e in self.foes(pteam) {
                    if self.pj[i].hit.contains(&e) { continue; }
                    let Some(u) = self.get(e) else { continue }; let rad = if u.cls == Cls::B { if u.r > 0.0 { u.r } else { 2.0 } } else { u.rad_of() };
                    if dist_seg_pub(u.x, u.z, px, pz, ex, ez) < pw + rad + 0.6 {
                        let (ux, uz) = (u.x, u.z); self.pj[i].hit.push(e);
                        self.hit_effects(po, e, &Eff::of(ab), pdmg, Some((pox, poz)));
                        self.emit_at(json!({"k": "ph", "x": r1(ux), "z": r1(uz), "c": pcol, "big": 1}), ux, uz, -1);
                    }
                }
                if !self.pj[i].eb && ab.end_burst > 0.0 {
                    self.pj[i].eb = true;
                    for e in self.foes(pteam) { let Some(u) = self.get(e) else { continue };
                        if u.cls != Cls::B && !self.pj[i].hit.contains(&e) && (u.x - ex).hypot(u.z - ez) < ab.end_burst + u.rad_of() {
                            let eff = Eff { slow: None, ..Eff::of(ab) }; self.hit_effects(po, e, &eff, pdmg * 0.5, Some((ex, ez))); } }
                    self.emit_at(json!({"k": "ph", "x": r1(ex), "z": r1(ez), "c": pcol, "big": 1, "r": ab.end_burst}), ex, ez, -1);
                }
                self.pj[i].life -= dt; if self.pj[i].life <= 0.0 { self.pj.remove(i); } continue;
            }
            let st = self.pj[i].left.min(self.pj[i].spd * dt); let (nx, nz) = (px + pdx * st, pz + pdz * st);
            let mut hit: Option<u32> = None; let mut hit_t = 1e9; let torn = ab.torn > 0.0; let mut thru: Vec<u32> = vec![];
            // Projectiles ignore walls and towers/nexus. They stop on the first enemy (champion, minion, jungle monster) along their path.
            for e in self.foes(pteam) {
                let Some(u) = self.get(e) else { continue };
                if u.cls == Cls::B || self.pj[i].hit.contains(&e) { continue; }
                if dist_seg_pub(u.x, u.z, px, pz, nx, nz) >= pw + u.rad_of() { continue; }
                if torn && u.cls != Cls::H { if u.cls == Cls::M { thru.push(e); } continue; }
                let tt = (u.x - px) * pdx + (u.z - pz) * pdz; if tt < hit_t { hit_t = tt; hit = Some(e); }
            }
            for e in thru { self.pj[i].hit.push(e); self.hit_effects(po, e, &Eff::of(ab), pdmg, Some((pox, poz))); if let Some(u) = self.get(e) { let (x, z) = (u.x, u.z); self.emit_at(json!({"k": "ph", "x": r1(x), "z": r1(z), "c": pcol, "big": 0}), x, z, -1); } }
            { let p = &mut self.pj[i]; p.x = nx; p.z = nz; p.left -= st; }
            if let Some(hid) = hit {
                self.pj[i].hit.push(hid);
                let (hx, hz) = { let u = self.get(hid).unwrap(); (u.x, u.z) };
                if torn {
                    self.reveal(hid, pteam);
                    { let tn = self.t; let u = self.gm(hid).unwrap(); u.stun = u.stun.max(tn + 2.0); u.air = tn + 2.0; u.path = vec![]; }
                    self.emit_at(json!({"k": "twl", "id": hid, "x": r1(hx), "z": r1(hz)}), hx, hz, -1);
                    if ab.aoe > 0.0 {
                        for e in self.foes(pteam) { let Some(u) = self.get(e) else { continue };
                            if u.cls != Cls::B && e != hid && (u.x - hx).hypot(u.z - hz) < ab.aoe + u.rad_of() {
                                let s = self.src_of(po); self.deal_dmg(s, e, pdmg * 0.5, b'm', false);
                                let tn = self.t; if let Some(u) = self.gm(e) { if u.cls == Cls::H { u.stun = u.stun.max(tn + 0.8); } } } }
                        self.emit_at(json!({"k": "ph", "x": r1(hx), "z": r1(hz), "c": pcol, "big": 1, "r": ab.aoe}), hx, hz, -1);
                    }
                    self.pj.remove(i); continue;
                }
                self.hit_effects(po, hid, &Eff::of(ab), pdmg, Some((pox, poz)));
                if ab.splash > 0.0 {
                    for e in self.foes(pteam) { let Some(u) = self.get(e) else { continue };
                        if u.cls != Cls::B && e != hid && (u.x - hx).hypot(u.z - hz) < ab.splash + u.rad_of() {
                            let eff = Eff { slow: if ab.splash_slow > 0.0 { ab.slow } else { None }, stun: 0.0, kb: if ab.splash_kb > 0.0 { ab.kb } else { 0.0 }, ..Eff::of(ab) };
                            self.hit_effects(po, e, &eff, pdmg * 0.65, Some((hx, hz))); } }
                }
                self.emit_at(json!({"k": "ph", "x": r1(hx), "z": r1(hz), "c": pcol, "big": if ab.splash > 0.0 { 1 } else { 0 }, "r": ab.splash}), hx, hz, -1);
                if ab.pierce <= 0.0 { self.pj.remove(i); continue; }
            }
            if self.pj[i].left <= 0.01 { self.pj.remove(i); }
        }
    }
    fn tick_traps(&mut self, dt: f64) {
        let t = self.t; let d = self.d();
        for i in (0..self.traps.len()).rev() {
            if t > self.traps[i].until { self.traps.remove(i); continue; } if t < self.traps[i].arm { continue; }
            let (tteam, tx, tz, tr, to, tdmg, tab) = { let x = &self.traps[i]; (x.team, x.x, x.z, x.r, x.o, x.dmg, x.ab) };
            let vic: Vec<u32> = self.foes(tteam).into_iter().filter(|e| self.get(*e).map(|u| u.cls != Cls::B && (u.x - tx).hypot(u.z - tz) < tr + u.rad_of() - 0.4).unwrap_or(false)).collect();
            if !vic.is_empty() {
                self.traps.remove(i); let col = d.spells[tab].col;
                self.emit_at(json!({"k": "trg", "x": r1(tx), "z": r1(tz), "r": tr, "c": col}), tx, tz, -1);
                self.emit(json!({"k": "trg", "x": r1(tx), "z": r1(tz), "r": tr, "c": col}), None, None, tteam);
                for e in vic { self.hit_effects(to, e, &Eff::of(&d.spells[tab]), tdmg, Some((tx, tz))); }
            }
        }
        for i in (0..self.bhs.len()).rev() {
            if t > self.bhs[i].until { self.bhs.remove(i); continue; } if t > self.bhs[i].t0 + self.bhs[i].life { continue; }
            self.bhs[i].acc += dt;
            let (bteam, bx, bz, br, bcore, bo, bacc) = { let b = &self.bhs[i]; (b.team, b.x, b.z, b.r, b.core, b.o, b.acc) };
            for e in self.foes(bteam) { let Some(u) = self.gm(e) else { continue }; if u.cls == Cls::B { continue; }
                let dd = (u.x - bx).hypot(u.z - bz); if dd > br + u.rad_of() * 0.5 { continue; }
                let pull = 12.5 * (0.9 + 0.6 * (1.0 - dd / br)) * dt; if dd > 0.6 { u.mv((bx - u.x) / dd, (bz - u.z) / dd, pull.min(dd)); } }
            if bacc >= 0.5 {
                self.bhs[i].acc -= 0.5; let (c_d, e_d, p_c, p_e) = { let b = &self.bhs[i]; (b.c_d, b.e_d, b.p_c, b.p_e) };
                for e in self.foes(bteam) { let Some(u) = self.get(e) else { continue }; if u.cls == Cls::B { continue; }
                    let dd = (u.x - bx).hypot(u.z - bz); if dd > br { continue; }
                    let dps = (if dd < bcore { c_d } else { e_d }) + if u.cls == Cls::H { u.maxhp * if dd < bcore { p_c } else { p_e } } else { 0.0 };
                    let s = self.src_of(bo); self.deal_dmg(s, e, dps * 0.5, b'm', false); }
            }
        }
        for id in self.all_units() {
            let Some(u) = self.get(id) else { continue }; let Some(bn) = u.bn else { continue };
            if bn.until <= t || u.hp <= 0.0 { self.gm(id).unwrap().bn = None; continue; }
            let mut fire = None;
            { let u = self.gm(id).unwrap(); let b = u.bn.as_mut().unwrap(); b.acc += dt; if b.acc >= 1.0 { b.acc -= 1.0; fire = Some((b.src, b.dmg)); } }
            if let Some((s, dmg)) = fire { let src = self.src_of(s); self.deal_dmg(src, id, dmg, b'm', true); }
        }
    }
    fn tick_minion(&mut self, id: u32, dt: f64) {
        let t = self.t;
        let Some(i) = self.minions.iter().position(|m| m.id == id) else { return };
        if self.minions[i].kb.is_some() { Self::step_kb(&mut self.minions[i], dt); return; }
        if self.minions[i].stun > t || self.minions[i].root > t { return; }
        self.minions[i].atk_t = (self.minions[i].atk_t - dt).max(0.0);
        let m = self.minions[i].clone();
        let mut tg: Option<U> = if m.tg != 0 { self.get(m.tg).cloned() } else { None };
        if let Some(g) = &tg { if g.dead || !g.alive || g.hp <= 0.0 || (g.x - m.x).hypot(g.z - m.z) > 14.0 || (g.cls == Cls::B && !self.targetable(g)) { tg = None; } }
        if tg.is_none() || self.tk % 10 == (m.id % 10) as u64 {
            let mut best: Option<U> = None; let mut bd = 1e9; let rg = m.range + 6.0;
            for e in &self.minions { if e.team != m.team { let d = (e.x - m.x).hypot(e.z - m.z); if d < rg && d < bd { best = Some(e.clone()); bd = d; } } }
            if best.is_none() { for e in &self.heroes { if e.team != m.team && !e.dead && self.seen_u(m.team, e) { let d = (e.x - m.x).hypot(e.z - m.z); if d < m.range + 3.0 && d < bd { best = Some(e.clone()); bd = d; } } } }
            if best.is_none() { for e in &self.blds { if e.team != m.team && e.alive && self.targetable(e) { let d = (e.x - m.x).hypot(e.z - m.z) - e.r; if d < m.range + 2.0 && d < bd { best = Some(e.clone()); bd = d; } } } }
            if best.is_some() { tg = best; }
        }
        self.minions[i].tg = tg.as_ref().map(|g| g.id).unwrap_or(0);
        if let Some(g) = tg {
            let d = (g.x - m.x).hypot(g.z - m.z) - if g.cls == Cls::B { g.r } else if g.rad > 0.0 { g.rad } else { 0.9 };
            self.minions[i].f = (g.z - m.z).atan2(g.x - m.x);
            if d <= m.range {
                if self.minions[i].atk_t <= 0.0 {
                    self.minions[i].atk_t = 1.1;
                    let dm = m.dmg + if m.dv > t { self.d().dv.buff_dmg } else { 0.0 }; let ranged = m.kd == 1 || m.kd == 2;
                    self.emit_at(json!({"k": "at", "a": m.id, "b": g.id, "ps": if ranged { 22 } else { 0 }, "c": -1 - m.kd as i32, "x": r1(m.x), "z": r1(m.z), "m": 1}), m.x, m.z, m.team);
                    let src = Src { id: m.id, cls: b'm', team: m.team, dmg_mul: 0.0, mpen: 0.0 };
                    self.q.push(Dq { t: t + if ranged { d / 22.0 } else { 0.2 }, src, tgt: g.id, dmg: dm, kind: DqKind::Plain });
                }
                return;
            }
            self.minions[i].mv((g.x - m.x) / (d + 1.0), (g.z - m.z) / (d + 1.0), m.spd * dt); return;
        }
        match m.mpath.get(m.wp) {
            None => { let nx = self.d().nex[(1 - m.team) as usize]; let d = (nx[0] - m.x).hypot(nx[1] - m.z); if d > 6.0 { self.minions[i].mv((nx[0] - m.x) / d, (nx[1] - m.z) / d, m.spd * dt); } }
            Some(wp) => { let d = (wp[0] - m.x).hypot(wp[1] - m.z); if d < 2.5 { self.minions[i].wp += 1; return; } self.minions[i].f = (wp[1] - m.z).atan2(wp[0] - m.x); self.minions[i].mv((wp[0] - m.x) / d, (wp[1] - m.z) / d, m.spd * dt); }
        }
    }
    fn tick_mon(&mut self, id: u32, dt: f64) {
        let t = self.t;
        let Some(i) = self.mons.iter().position(|m| m.id == id) else { return };
        if self.mons[i].kb.is_some() { Self::step_kb(&mut self.mons[i], dt); return; }
        if self.mons[i].stun > t || self.mons[i].root > t { return; }
        self.mons[i].atk_t = (self.mons[i].atk_t - dt).max(0.0);
        let m = self.mons[i].clone();
        let mut tg: Option<U> = if m.tg != 0 { self.get(m.tg).cloned() } else { None };
        if let Some(g) = &tg { if g.dead || g.hp <= 0.0 || (g.x - m.hx).hypot(g.z - m.hz0) > 24.0 { tg = None; self.mons[i].tg = 0; self.mons[i].back = true; } }
        if tg.is_none() && !self.mons[i].back {
            let reach = if m.hit > 0.0 { 14.0 } else { 5.5 };
            if let Some(h) = self.heroes.iter().find(|h| !h.dead && (h.x - m.x).hypot(h.z - m.z) < reach).cloned() {
                self.mons[i].tg = h.id; tg = Some(h.clone());
                let ids = self.camps[m.camp].mons.clone(); for o in ids { if let Some(om) = self.gm(o) { if om.tg == 0 { om.tg = h.id; } } }
            }
        }
        if self.mons[i].hit > 0.0 && t - self.mons[i].hit > 6.0 { self.mons[i].hit = 0.0; }
        if self.mons[i].back {
            let d = (m.hx - m.x).hypot(m.hz0 - m.z); let mm = &mut self.mons[i]; mm.hp = (mm.hp + mm.maxhp * 0.2 * dt).min(mm.maxhp);
            if d < 0.5 { mm.back = false; } else { mm.mv((m.hx - m.x) / d, (m.hz0 - m.z) / d, m.spd * 1.6 * dt); } return;
        }
        let Some(g) = tg else { return };
        let d = (g.x - m.x).hypot(g.z - m.z); self.mons[i].f = (g.z - m.z).atan2(g.x - m.x);
        if d <= m.range + m.rad * 0.5 {
            if self.mons[i].atk_t <= 0.0 {
                self.mons[i].atk_t = m.rate;
                self.emit_at(json!({"k": "at", "a": m.id, "b": g.id, "ps": 0, "c": -9, "x": r1(m.x), "z": r1(m.z), "m": 1}), m.x, m.z, -1);
                let src = Src { id: m.id, cls: b'j', team: -1, dmg_mul: 0.0, mpen: 0.0 };
                self.q.push(Dq { t: t + 0.25, src, tgt: g.id, dmg: m.dmg * (1.0 + t / 1500.0), kind: DqKind::Plain });
            }
            return;
        }
        self.mons[i].mv((g.x - m.x) / d, (g.z - m.z) / d, m.spd * dt);
    }
    fn tick_turret(&mut self, id: u32, dt: f64) {
        let t = self.t;
        let Some(i) = self.blds.iter().position(|b| b.id == id) else { return };
        self.blds[i].atk_t = (self.blds[i].atk_t - dt).max(0.0);
        let b = self.blds[i].clone();
        let mut tg: Option<U> = if b.tg != 0 { self.get(b.tg).cloned() } else { None };
        if let Some(g) = &tg { if g.dead || g.hp <= 0.0 || (g.x - b.x).hypot(g.z - b.z) > b.range + 1.0 || (g.cls == Cls::H && !self.seen_u(b.team, g)) { tg = None; self.blds[i].stk = 0; } }
        if tg.is_none() || self.tk % 8 == 0 {
            let mut best: Option<U> = None; let mut bd = 1e9;
            for e in &self.minions { if e.team != b.team { let d = (e.x - b.x).hypot(e.z - b.z); if d < b.range && d < bd { best = Some(e.clone()); bd = d; } } }
            if best.is_none() { for e in &self.heroes { if e.team != b.team && !e.dead && self.seen_u(b.team, e) { let d = (e.x - b.x).hypot(e.z - b.z); if d < b.range && d < bd { best = Some(e.clone()); bd = d; } } } }
            if let Some(bs) = best { if tg.as_ref().map(|g| g.id) != Some(bs.id) { tg = Some(bs); self.blds[i].stk = 0; } }
        }
        self.blds[i].tg = tg.as_ref().map(|g| g.id).unwrap_or(0);
        if let Some(g) = tg { if self.blds[i].atk_t <= 0.0 {
            self.blds[i].atk_t = 1.15; self.blds[i].stk = (self.blds[i].stk + 1).min(3); let stk = self.blds[i].stk;
            let dm = b.dmg * (if g.cls == Cls::H { 1.0 + 0.3 * (stk - 1) as f64 } else if g.cls == Cls::M { if g.kd == 2 { 0.6 } else { 1.4 } } else { 1.0 }) * (1.0 + t / 2400.0);
            self.emit_at(json!({"k": "tat", "a": b.id, "b": g.id, "s": stk, "tm": b.team, "x": r1(b.x), "z": r1(b.z), "tx": r1(g.x), "tz": r1(g.z)}), b.x, b.z, b.team);
            let src = Src { id: b.id, cls: b'b', team: b.team, dmg_mul: 0.0, mpen: 0.0 };
            self.q.push(Dq { t: t + (g.x - b.x).hypot(g.z - b.z) / 40.0, src, tgt: g.id, dmg: dm, kind: DqKind::Turret(b.id) });
        } }
    }

    // ---------------------------------------------------------------- bots
    fn bot_ai(&mut self, id: u32, dt: f64) {
        let d = self.d(); let t = self.t;
        let Some(i) = self.heroes.iter().position(|h| h.id == id) else { return };
        self.heroes[i].ai_t -= dt; if self.heroes[i].ai_t > 0.0 { return; } self.heroes[i].ai_t = 0.25;
        let h = self.heroes[i].clone(); let f = d.fount[h.team as usize];
        let in_b = (h.x - f[0]).hypot(h.z - f[1]) < d.fr + 6.0;
        self.heroes[i].dir = None;
        if in_b {
            let mut guard = 0;
            while guard < 3 { guard += 1; let hh = &mut self.heroes[i];
                if hh.items.len() < 6 && hh.items.iter().flatten().count() < d.bot_build.len() { let it = d.bot_build[hh.items.len()]; if hh.gold < d.items[it].cost { break; } hh.gold -= d.items[it].cost; hh.items.push(Some(it)); hh.dirty = true; } else { break; } }
        }
        let h = self.heroes[i].clone();
        let low = h.hp < h.maxhp * 0.32; let mut path = d.lanes[h.lane].clone(); if h.team != 0 { path.reverse(); }
        if low || (h.mp < 30.0 && h.hp < h.maxhp * 0.6) {
            self.heroes[i].chase = 0;
            if !in_b && (h.path.is_empty() || t - h.path_t > 2.0) { self.heroes[i].path = find_path(h.x, h.z, f[0], f[1]); self.heroes[i].path_t = t; }
            if !in_b { return; } if h.hp < h.maxhp * 0.9 { return; }
        }
        // pick a fight
        let mut target: Option<U> = None; let mut td = 1e9; let rng = d.ch[h.ch].rng;
        for e in self.foes(h.team) { let Some(u) = self.get(e) else { continue };
            if u.cls == Cls::B && u.kind != b't' { continue; }
            let dd = (u.x - h.x).hypot(u.z - h.z); let w = dd - if u.cls == Cls::H { 4.0 } else { 0.0 };
            if dd < rng + 4.0 && w < td && (u.kind != b't' || self.minions.iter().any(|m| m.team == h.team && (m.x - u.x).hypot(m.z - u.z) < 14.0)) { target = Some(u.clone()); td = w; } }
        let enemies: Vec<U> = self.heroes.iter().filter(|e| e.team != h.team && !e.dead && (e.x - h.x).hypot(e.z - h.z) < 28.0 && self.seen_u(h.team, e)).cloned().collect();
        for e in enemies {
            let dd = (e.x - h.x).hypot(e.z - h.z); let hh = self.get(id).unwrap().clone();
            if hh.hp < hh.maxhp * 0.5 && dd < 16.0 && hh.cd[7] <= t && hh.mp >= 55.0 { self.cast(id, 7, e.x, e.z); }
            else { for si in [9usize, 4, 0, 1, 2, 5, 10, 8, 3, 11] { let ab = &d.spells[si]; let hh = self.get(id).unwrap();
                if (hh.lvl as f64) < ab.lv() || hh.cd[si] > t || hh.mp < ab.mp || dd > ab.rng - 1.0 { continue; } self.cast(id, si as i32, e.x, e.z); break; } }
            if target.is_none() || e.cls == Cls::H { target = Some(e); }
        }
        if let Some(tg) = &target { if !(tg.cls == Cls::B && !self.targetable(tg)) { self.heroes[i].chase = tg.id; return; } }
        self.heroes[i].chase = 0;
        // advance behind the allied wave
        let (mut tx, mut tz): (Option<f64>, Option<f64>) = (None, None); let mut best: i64 = -1;
        for m in &self.minions { if m.team == h.team && m.ln == h.lane { let idx = m.wp as i64; if idx > best { best = idx; tx = Some(m.x); tz = Some(m.z); } } }
        if tx.is_none() {
            let mut tur: Option<&U> = None; let mut bd = -1.0;
            for b in &self.blds { if b.team == h.team && b.kind == b't' && b.alive && b.bl_lane == h.lane { let dd = (b.x - f[0]).hypot(b.z - f[1]); if dd >= bd { bd = dd; tur = Some(b); } } }
            if let Some(tu) = tur { let o = if h.team != 0 { -3.0 } else { 3.0 }; tx = Some(tu.x - o); tz = Some(tu.z - o); } else { tx = Some(path[2][0]); tz = Some(path[2][1]); }
        }
        let (tx, tz) = (tx.unwrap(), tz.unwrap());
        let hh = &self.heroes[i];
        if (tx - h.x).hypot(tz - h.z) > 4.0 && (hh.path.is_empty() || t - hh.path_t > 1.2) { let p = find_path(h.x, h.z, tx + rnd(-3.0, 3.0), tz + rnd(-3.0, 3.0)); self.heroes[i].path = p; self.heroes[i].path_t = t; }
    }

    // ---------------------------------------------------------------- inbound
    fn on_msg(&mut self, pid: u32, m: &Value) {
        if self.phase == "end" { return; }
        let Some(pi) = self.pidx(pid) else { return }; let hid = self.players[pi].hero;
        let d = self.d(); let now = self.t;
        let Some(hi) = self.heroes.iter().position(|h| h.id == hid) else { return };
        match m.get("t").and_then(|t| t.as_str()).unwrap_or("") {
            "mv" => {
                if self.clk - self.heroes[hi].mv_t < 0.04 { return; } self.heroes[hi].mv_t = self.clk;
                let h = &self.heroes[hi];
                if !h.dead && h.stun <= now {
                    let (x, z) = (jf0(m, "x"), jf0(m, "z")); let (hx, hz) = (h.x, h.z);
                    let p = find_path(hx, hz, clamp(x, -145.0, 145.0), clamp(z, -145.0, 145.0));
                    let h = &mut self.heroes[hi]; h.chase = 0; h.dir = None; h.rc = 0.0; h.path = p;
                }
            }
            "dir" => {
                let f = |k: &str| { let v = jf(m, k); clamp(if v.is_finite() { v } else { 0.0 }, -1.0, 1.0) };
                let (dx, dz) = (f("x"), f("z")); let clk = self.clk; let h = &mut self.heroes[hi]; h.dir_t = clk;
                if dx.hypot(dz) < 0.06 { h.dir = None; } else { h.dir = Some([dx, dz]); h.path = vec![]; h.chase = 0; h.rc = 0.0; }
            }
            "atk" => {
                if self.heroes[hi].dead { return; }
                let id = ji(m, "id"); let h = self.heroes[hi].clone();
                let mut tg: Option<u32> = if id != 0 { self.get(id as u32).filter(|_| id > 0).map(|u| u.id) } else { None };
                if tg.is_none() {
                    let mut bd = 1e9; let rng = d.ch[h.ch].rng + 2.5;
                    for e in self.foes(h.team) { let Some(u) = self.get(e) else { continue };
                        if u.cls == Cls::B && !self.targetable(u) { continue; } if u.cls == Cls::H && !self.seen_u(h.team, u) { continue; }
                        let dd = (u.x - h.x).hypot(u.z - h.z) - if u.cls == Cls::B { u.r } else { 0.0 }; let w = dd - if u.cls == Cls::H { 3.0 } else { 0.0 };
                        if dd < rng && w < bd { tg = Some(e); bd = w; } }
                }
                if let Some(t) = tg { if self.get(t).map(|u| u.team != h.team).unwrap_or(false) { let hh = &mut self.heroes[hi]; hh.chase = t; hh.dir = None; hh.path = vec![]; } }
            }
            "sk" => {
                self.heroes[hi].skin = ji(m, "sk") % 3;
                let (hx, hz) = (self.heroes[hi].x, self.heroes[hi].z);
                let x = jf(m, "x"); let z = jf(m, "z");
                self.cast(hid, ji(m, "i"), if x.is_finite() && x != 0.0 { x } else { hx }, if z.is_finite() && z != 0.0 { z } else { hz });
            }
            "rc" => { let h = &self.heroes[hi]; if !h.dead && h.rc == 0.0 && h.stun <= now { let (id, x, z, team) = (h.id, h.x, h.z, h.team); let h = &mut self.heroes[hi]; h.rc = 10.0; h.path = vec![]; h.chase = 0; h.dir = None; self.emit_at(json!({"k": "rcs", "id": id, "x": r1(x), "z": r1(z)}), x, z, team); } }
            "buy" => {
                let it = ji(m, "it"); if it < 0 || it as usize >= d.items.len() { return; } let it = it as usize; let def = &d.items[it];
                let h = self.heroes[hi].clone(); let f = d.fount[h.team as usize];
                if !(h.dead || (h.x - f[0]).hypot(h.z - f[1]) < d.fr + 10.0) { self.to(pid, json!({"t": "ev", "k": "msg", "s": "You can only shop at your base (or while dead)."})); return; }
                if h.gold < def.cost { self.to(pid, json!({"t": "ev", "k": "msg", "s": "Not enough gold."})); return; }
                if it == 0 { let hh = &mut self.heroes[hi]; hh.gold -= def.cost; hh.pot = (if hh.pot > now { hh.pot } else { now }) + 6.0; return; }
                let slot = h.items.iter().position(|x| x.is_none());
                if h.items.len() >= 6 && slot.is_none() { self.to(pid, json!({"t": "ev", "k": "msg", "s": "Inventory full."})); return; }
                if def.cat == "boots" && h.items.iter().flatten().any(|x| d.items[*x].cat == "boots") { self.to(pid, json!({"t": "ev", "k": "msg", "s": "You already own boots."})); return; }
                let hh = &mut self.heroes[hi]; hh.gold -= def.cost; match slot { Some(s) => hh.items[s] = Some(it), None => hh.items.push(Some(it)) } hh.dirty = true;
            }
            "sell" => {
                let s = ji(m, "s"); let h = &self.heroes[hi]; let f = d.fount[h.team as usize];
                if s < 0 || s as usize >= h.items.len() { return; } let Some(it) = h.items[s as usize] else { return };
                if !(h.dead || (h.x - f[0]).hypot(h.z - f[1]) < d.fr + 10.0) { return; }
                let hh = &mut self.heroes[hi]; hh.gold += (d.items[it].cost * 0.7).floor(); hh.items[s as usize] = None; hh.dirty = true;
            }
            _ => {}
        }
    }

    // ---------------------------------------------------------------- outbound
    fn hv(&self, h: &U) -> Value {
        let t = self.t;
        let flags = (h.dead as i32) | if h.rc > 0.0 { 2 } else { 0 } | if h.stun > t { 4 } else { 0 } | if h.slow[1] > t { 8 } else { 0 } | if h.hz { 16 } else { 0 } | if h.sh[1] > t && h.sh[0] > 0.0 { 32 } else { 0 } | if h.haste[1] > t { 64 } else { 0 } | if h.air > t { 256 } else { 0 } | if h.root > t { 512 } else { 0 };
        json!([h.id, h.team, h.ch, r1(h.x), r1(h.z), jsround(h.hp), h.maxhp, h.lvl, flags, r1(h.f), if h.mp != 0.0 { jsround(h.mp) } else { 0.0 }, h.maxmp])
    }
    fn team_body(&self, team: usize) -> String {
        let t = self.t; let tm = team as i32; let d = self.d();
        let (mut hs, mut ms, mut js, mut ps) = (vec![], vec![], vec![], vec![]);
        for h in &self.heroes { if h.team == tm || (!h.dead && self.seen_u(tm, h)) { hs.push(self.hv(h)); } }
        for m in &self.minions { if m.team == tm || self.seen_u(tm, m) { ms.push(json!([m.id, m.kd, m.team, r1(m.x), r1(m.z), jsround(m.hp), jsround(m.maxhp), r1(m.f)])); } }
        for m in &self.mons { if self.seen(team, m.x, m.z, None) { js.push(json!([m.id, d.mons[m.mtype].0, r1(m.x), r1(m.z), jsround(m.hp), jsround(m.maxhp), r1(m.f), if m.tg != 0 { 1 } else { 0 }])); } }
        for p in &self.pj { if !(p.wait > 0.0) && !p.beam && (p.team == tm || self.seen(team, p.x, p.z, None)) { ps.push(json!([p.id, p.c, p.i, r1(p.x), r1(p.z), r1(p.dx), r1(p.dz), p.team])); } }
        let mut s = format!("\"h\":{},\"m\":{},\"j\":{},\"p\":{}", Value::Array(hs), Value::Array(ms), Value::Array(js), Value::Array(ps));
        let tr: Vec<Value> = self.traps.iter().filter(|x| x.team == tm).map(|x| json!([x.id, r1(x.x), r1(x.z), x.r, if t >= x.arm { 1 } else { 0 }])).collect();
        if !tr.is_empty() { s += &format!(",\"tr\":{}", Value::Array(tr)); }
        let bh: Vec<Value> = self.bhs.iter().filter(|x| x.team == tm || self.seen(team, x.x, x.z, None)).map(|x| json!([x.id, r1(x.x), r1(x.z), x.r, x.core, r1((x.t0 + x.life - t).max(0.0)), x.team, r1(t - x.t0)])).collect();
        if !bh.is_empty() { s += &format!(",\"bh\":{}", Value::Array(bh)); }
        let dw: Vec<Value> = self.dws.iter().filter(|w| !(w.delay > 0.0)).map(|w| json!([w.kind, w.team, r1(w.x), r1(w.z), r1(w.r)])).collect();
        if !dw.is_empty() { s += &format!(",\"dw\":{}", Value::Array(dw)); }
        let dg: Vec<Value> = self.dvs.iter().filter(|x| x.team == tm || self.seen(team, x.x, x.z, None)).map(|x| json!([x.id, x.team, r1(x.x), r1(x.z), x.n, r1(t - x.t0)])).collect();
        if !dg.is_empty() { s += &format!(",\"dg\":{}", Value::Array(dg)); }
        s
    }
    fn send_score(&self, final_: bool) {
        let rows: Vec<Value> = self.heroes.iter().map(|h| json!([h.id, h.name, h.team, h.ch, h.lvl, h.k, h.d, h.a, h.cs, h.items, jsround(h.gold)])).collect();
        let msg = json!({"t": "ro", "rows": rows, "final": if final_ && self.phase == "end" { 1 } else { 0 }, "w": self.winner, "T": r1(self.t)}).to_string();
        for p in &self.players { if let Some(o) = &p.out { let _ = o.try_send(Utf8Bytes::from(msg.clone())); } }
    }
}

impl World for Game {
    fn attach(&mut self, a: Attach, _hub: &Hub, _key: RoomKey) {
        let d = self.d();
        let hid;
        if a.resume {
            let Some(pi) = self.pidx(a.pid) else { return };
            let p = &mut self.players[pi]; p.leave_at = None; p.out = Some(a.out.clone()); p.conn = a.conn; hid = p.hero;
        } else {
            let Some((name, ch)) = a.join.clone() else { return };
            let ch = (ch.max(0) as usize).min(d.ch.len() - 1);
            // addHuman: fill the emptier team, taking over the first bot slot
            let cnt = [self.heroes.iter().filter(|h| h.p.is_some() && h.team == 0).count(), self.heroes.iter().filter(|h| h.p.is_some() && h.team == 1).count()];
            let team = if cnt[0] <= cnt[1] { 0 } else { 1 };
            let mut cands: Vec<usize> = (0..self.heroes.len()).filter(|&i| self.heroes[i].team == team && self.heroes[i].bot).collect();
            if cands.is_empty() { cands = (0..self.heroes.len()).filter(|&i| self.heroes[i].bot).collect(); }
            cands.sort_by_key(|&i| self.heroes[i].slot);
            let Some(&hi) = cands.first() else { let _ = a.out.try_send(Utf8Bytes::from(json!({"t": "full"}).to_string())); return };
            let gold = 500.0 + (self.t * 2.0).floor().min(2500.0);
            { let h = &mut self.heroes[hi]; h.bot = false; h.p = Some(a.pid); h.name = name; h.ch = ch; h.gold = gold; h.lane = 1; h.items = vec![]; h.buffs = vec![]; h.dirty = true; }
            self.calc(hi); let h = &mut self.heroes[hi]; h.hp = h.maxhp; h.mp = h.maxmp; hid = h.id;
            self.players.push(RP { id: a.pid, sid: a.sid.clone(), out: Some(a.out.clone()), conn: a.conn, hero: hid, leave_at: None });
        }
        let h = self.get(hid).unwrap();
        let blds: Vec<Value> = self.blds.iter().map(|b| json!([b.id, (b.kind as char).to_string(), b.team, lane_name(b.bl_lane), b.tier, b.x, b.z, b.maxhp, b.r])).collect();
        let hi = json!({"t": "hi", "id": hid, "team": h.team, "ch": h.ch, "room": self.id, "resumed": a.resume, "map": d.map_msg, "blds": blds, "T": r1(self.t), "ph": self.phase});
        let _ = a.out.try_send(Utf8Bytes::from(hi.to_string()));
        if !a.resume { self.send_score(false); }
    }
    fn message(&mut self, pid: u32, conn: u64, m: Value) {
        let Some(pi) = self.pidx(pid) else { return };
        if self.players[pi].conn != conn { return; }
        self.on_msg(pid, &m);
    }
    fn detach(&mut self, pid: u32, conn: u64) {
        let Some(pi) = self.pidx(pid) else { return }; let p = &mut self.players[pi];
        if p.conn != conn { return; }
        p.out = None; p.leave_at = Some(Instant::now() + GRACE);
    }
    fn kick(&mut self, _pid: u32, _hub: &Hub, _key: RoomKey) {}
    fn step(&mut self, dt: f64, hub: &Hub, key: RoomKey) {
        let now = Instant::now();
        let gone: Vec<u32> = self.players.iter().filter(|p| p.out.is_none() && p.leave_at.map(|t| now >= t).unwrap_or(false)).map(|p| p.id).collect();
        for pid in gone {   // dropHuman: the hero stays in the match as a bot
            let Some(pi) = self.pidx(pid) else { continue }; let p = self.players.remove(pi);
            if let Some(h) = self.gm(p.hero) { h.p = None; h.bot = true; h.name = format!("{} (bot)", h.name); h.dir = None; }
            hub.released(key, pid, p.sid.as_deref());
        }
        self.tick(dt);
    }
    fn broadcast(&mut self) {
        if self.players.is_empty() { self.msg = [vec![], vec![]]; return; }
        let t = self.t; let d = self.d();
        let bodies = [self.team_body(0), self.team_body(1)];
        let bl = if t % 1.0 < 0.1 { Some(Value::Array(self.blds.iter().map(|b| json!([b.id, jsround(b.hp), if b.alive { 1 } else { 0 }])).collect()).to_string()) } else { None };
        let zn = if self.zn.is_empty() { None } else { Some(Value::Array(self.zn.iter().map(|z| json!([z.id, r1(z.x), r1(z.z), z.r, r1(z.t), z.team, z.spell])).collect()).to_string()) };
        let head = format!("{{\"t\":\"s\",\"T\":{},\"ph\":\"{}\",\"pre\":{}", r1(t), self.phase, r1(self.pre));
        for p in &self.players {
            let Some(out) = &p.out else { continue }; let Some(h) = self.get(p.hero) else { continue }; let tm = h.team as usize;
            let me = json!({"hp": jsround(h.hp), "mhp": h.maxhp, "mp": jsround(h.mp), "mmp": h.maxmp, "g": jsround(h.gold), "xp": jsround(h.xp), "xn": need(h.lvl), "l": h.lvl,
                "cd": h.cd.iter().map(|c| (r1(c - t)).max(0.0)).collect::<Vec<_>>(), "it": h.items, "x": r1(h.x), "z": r1(h.z), "rt": if h.dead { r1(h.resp_t) } else { 0.0 }, "rc": r1(h.rc),
                "ap": h.ap, "ad": jsround(h.ad), "ar": jsround(h.ar), "mr": jsround(h.mr), "ms": r1(h.ms0), "cdr": jsround(h.cdr * 100.0), "k": h.k, "d": h.d, "a": h.a, "cs": h.cs, "pot": if h.pot > t { 1 } else { 0 },
                "bf": h.buffs.iter().filter(|b| b.1 > t).map(|b| json!([b.0, jsround(b.1 - t)])).collect::<Vec<_>>(), "dr": self.drag[tm], "dd": self.drag[1 - tm], "hd": self.hide_state(h)});
            let mut s = format!("{},{},\"me\":{}", head, bodies[tm], me);
            if !self.msg[tm].is_empty() { s += &format!(",\"ev\":{}", Value::Array(self.msg[tm].clone())); }
            if let Some(b) = &bl { s += &format!(",\"bd\":{}", b); }
            if let Some(z) = &zn { s += &format!(",\"zn\":{}", z); }
            s += &format!(",\"kl\":[{},{}]}}", self.kills[0], self.kills[1]);
            let _ = out.try_send(Utf8Bytes::from(s));
        }
        let _ = d;
        self.msg = [vec![], vec![]];
        self.bc += 1; if self.bc % 20 == 0 { self.send_score(false); }
    }
    fn want_close(&mut self, dt: f64) -> bool { if self.players.is_empty() { self.idle += dt; self.idle > 30.0 } else { self.idle = 0.0; false } }
}

#[cfg(test)]
mod sim_tests {
    use super::*;
    fn game() -> Game { std::env::set_var("PRE_S", "1"); Game::new(1) }
    #[test]
    fn camps_spawn_and_minions_march() {
        let mut g = game();
        for _ in 0..(40 * 20) { g.tick(0.05); }   // 40 s of play
        assert_eq!(g.phase, "play");
        assert_eq!(g.mons.len(), 32, "all 12 lane/jungle camps should be up after the first spawn");
        assert!(g.wave >= 1 && !g.minions.is_empty(), "minion waves must spawn");
        assert_eq!(g.heroes.len(), 10);
    }
    #[test]
    fn bots_play_a_full_match_without_panicking() {
        let mut g = game(); std::env::set_var("START_LVL", "1");
        for i in 0..(20 * 60 * 25) { g.tick(0.05); if g.phase == "end" { println!("match ended at tick {i}, winner {}", g.winner); break; } }
        assert!(g.kills[0] + g.kills[1] > 0, "bots should fight");
        assert!(g.heroes.iter().any(|h| h.lvl > 1));
        let q: usize = g.msg[0].len() + g.msg[1].len(); assert!(q > 0);
    }
}
