//! Rift Arena static data: champions, spells, items, map geometry, A* pathfinding.
//! Balance numbers live in data/rift.json (extracted from the original Node server); the map is generated here
//! with exactly the same seeded algorithm as the client expects.
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::OnceLock;

pub const GN: usize = 150;
pub const CS: f64 = 2.0;
pub const GO: f64 = 150.0;
pub const GROVE_SHARED_SIGHT: bool = true;
pub const REVEAL_SECS: f64 = 3.0;

#[derive(Deserialize, Clone)]
pub struct Champ { pub n: String, pub role: String, pub col: u32, pub rng: f64, pub ms: f64, pub hp: [f64; 2], pub mp: [f64; 2], pub ad: [f64; 2], pub ar: [f64; 2], pub mr: [f64; 2], pub ai: f64, pub ps: f64 }

#[derive(Deserialize, Clone, Default)]
#[serde(default)]
pub struct Land { pub r: f64, pub dmg: [f64; 2], pub ap: f64, pub kb: f64, pub slow: Option<[f64; 2]> }

#[derive(Deserialize, Clone, Copy, PartialEq, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum Ak { #[default] Line, Circle, Trap, Bh, Flash, Shield }

#[derive(Deserialize, Clone, Default)]
#[serde(default)]
pub struct Ab {
    pub n: String, pub ic: String, pub k: Ak, pub cd: f64, pub mp: f64, pub rng: f64, pub w: f64, pub spd: f64, pub dmg: Option<[f64; 2]>, pub ap: f64,
    pub ty: Option<String>, pub splash: f64, pub chg: f64, pub beam: f64, pub pierce: f64, #[serde(rename = "endBurst")] pub end_burst: f64,
    pub slow: Option<[f64; 2]>, #[serde(rename = "splashSlow")] pub splash_slow: f64, pub r: f64, pub arm: f64, pub life: f64, pub root: f64, pub delay: f64,
    pub echo: f64, pub stun: f64, pub cnt: f64, pub spread: f64, pub dist: f64, pub land: Option<Land>, pub sh: [f64; 2], pub dur: f64, pub share: f64,
    pub kb: f64, #[serde(rename = "splashKb")] pub splash_kb: f64, pub torn: f64, pub aoe: f64, pub core: f64,
    #[serde(rename = "dEdge")] pub d_edge: [f64; 2], #[serde(rename = "dCore")] pub d_core: [f64; 2], #[serde(rename = "pctE")] pub pct_e: f64, #[serde(rename = "pctC")] pub pct_c: f64,
    pub col: u32, pub d: String, pub lv: f64,
}
impl Ab { pub fn lv(&self) -> f64 { if self.lv > 0.0 { self.lv } else { 1.0 } } pub fn ty(&self) -> u8 { match self.ty.as_deref() { Some("p") => b'p', Some("t") => b't', _ => b'm' } } }

/// Item effects (non-stat keys) — `Fx` in the Node code
#[derive(Clone, Copy, Default)]
pub struct Fx { pub thorns: f64, pub ward: f64, pub burn: f64, pub chill: f64, pub vamp: f64, pub surge: f64, pub exec: f64, pub combo: f64, pub mref: f64, pub lvamp: f64 }
#[derive(Clone, Copy, Default)]
pub struct Stats { pub ap: f64, pub hp: f64, pub ar: f64, pub mr: f64, pub mp: f64, pub ms: f64, pub hpr: f64, pub cdr: f64, pub mpen: f64, pub ap_pct: f64, pub ad: f64 }
#[derive(Clone)]
pub struct Item { pub cost: f64, pub cat: String, pub st: Stats, pub fx: Fx }

pub struct MonDef { pub hp: f64, pub dmg: f64, pub range: f64, pub rate: f64, pub rad: f64, pub spd: f64, pub gold: f64, pub xp: f64, pub buff: Option<String> }
pub struct Dv { pub t: [f64; 3], pub windup: f64, pub speed: f64, pub reach: f64, pub buff_dur: f64, pub buff_dmg: f64, pub stay: f64 }

#[derive(Deserialize)]
struct Raw {
    #[serde(rename = "CH")] ch: Vec<Champ>, #[serde(rename = "SPELLS")] spells: Vec<Ab>, #[serde(rename = "ITEMS")] items: Vec<Value>,
    #[serde(rename = "BOT_BUILD")] bot_build: Vec<usize>, #[serde(rename = "LANE_W")] lane_w: f64, #[serde(rename = "LANES")] lanes: HashMap<String, Vec<[f64; 2]>>,
    #[serde(rename = "NEX")] nex: [[f64; 2]; 2], #[serde(rename = "FOUNT")] fount: [[f64; 2]; 2], #[serde(rename = "FR")] fr: f64,
    #[serde(rename = "BLD_BLUE")] bld_blue: Vec<(String, String, i32, f64, f64)>,
    #[serde(rename = "CAMP_BASE")] camp_base: Vec<(String, f64, f64)>, #[serde(rename = "CAMP_MIR")] camp_mir: HashMap<String, String>,
    #[serde(rename = "MON")] mon: HashMap<String, Vec<Value>>, #[serde(rename = "CAMP_COMP")] camp_comp: HashMap<String, Vec<(String, f64, f64)>>,
    #[serde(rename = "CAMP_RESP")] camp_resp: HashMap<String, f64>, #[serde(rename = "CAMP_FIRST")] camp_first: HashMap<String, f64>,
    #[serde(rename = "DV")] dv: Value, #[serde(rename = "BUSH_HALF")] bush_half: Vec<[f64; 3]>,
}

pub const LNAMES: [&str; 3] = ["top", "mid", "bot"];
pub fn lane_idx(s: &str) -> usize { match s { "top" => 0, "mid" => 1, "bot" => 2, _ => 3 } }
pub fn lane_name(i: usize) -> &'static str { match i { 0 => "top", 1 => "mid", 2 => "bot", _ => "nex" } }

pub struct Data {
    pub ch: Vec<Champ>, pub spells: Vec<Ab>, pub items: Vec<Item>, pub items_json: Vec<Value>, pub bot_build: Vec<usize>,
    pub lane_w: f64, pub lanes: [Vec<[f64; 2]>; 3], pub nex: [[f64; 2]; 2], pub fount: [[f64; 2]; 2], pub fr: f64,
    pub bld_blue: Vec<(u8, usize, i32, f64, f64)>,
    pub mons: Vec<(String, MonDef)>, pub camp_comp: HashMap<String, Vec<(usize, f64, f64)>>, pub camp_resp: HashMap<String, f64>, pub camp_first: HashMap<String, f64>,
    pub dv: Dv,
    // generated map
    pub rocks: Vec<[f64; 3]>, pub bushes: Vec<[f64; 4]>, pub camps: Vec<(String, f64, f64)>, pub grid: Vec<u8>,
    pub map_msg: Value, pub defs_msg: String,
}
impl Data { pub fn mon_idx(&self, name: &str) -> usize { self.mons.iter().position(|m| m.0 == name).expect("monster type") } }

static DATA: OnceLock<Data> = OnceLock::new();
pub fn data() -> &'static Data { DATA.get_or_init(build) }
pub fn defs_msg() -> &'static str { &data().defs_msg }

fn r1(v: f64) -> f64 { ((v * 10.0) + 0.5).floor() / 10.0 }
fn neg(p: [f64; 2]) -> [f64; 2] { [-p[0], -p[1]] }
fn ref2(p: [f64; 2]) -> [f64; 2] { [-p[1], -p[0]] }
pub fn cell_of(v: f64) -> i64 { ((v + GO) / CS).floor() as i64 }

fn dist_seg(px: f64, pz: f64, ax: f64, az: f64, bx: f64, bz: f64) -> f64 {
    let (vx, vz) = (bx - ax, bz - az); let l2 = vx * vx + vz * vz;
    let t = if l2 > 0.0 { (((px - ax) * vx + (pz - az) * vz) / l2).max(0.0).min(1.0) } else { 0.0 };
    (px - ax - vx * t).hypot(pz - az - vz * t)
}
pub fn dist_seg_pub(px: f64, pz: f64, ax: f64, az: f64, bx: f64, bz: f64) -> f64 { dist_seg(px, pz, ax, az, bx, bz) }
fn dist_poly(px: f64, pz: f64, poly: &[[f64; 2]]) -> f64 { let mut d = 1e9f64; for i in 0..poly.len() - 1 { d = d.min(dist_seg(px, pz, poly[i][0], poly[i][1], poly[i + 1][0], poly[i + 1][1])); } d }

fn build() -> Data {
    let raw: Raw = serde_json::from_str(include_str!("../data/rift.json")).expect("rift.json");
    let mut spells = raw.spells;
    let items_json = raw.items.clone();
    let mut items = vec![];
    for it in &raw.items {
        let a = it.as_array().unwrap(); let st = a[3].as_object().unwrap();
        let (mut s, mut fx) = (Stats::default(), Fx::default());
        for (k, v) in st {
            let v = v.as_f64().unwrap();
            match k.as_str() { "ap" => s.ap += v, "hp" => s.hp += v, "ar" => s.ar += v, "mr" => s.mr += v, "mp" => s.mp += v, "ms" => s.ms += v, "hpr" => s.hpr += v, "cdr" => s.cdr += v, "mpen" => s.mpen += v, "apPct" => s.ap_pct += v, "ad" => s.ad += v,
                "thorns" => fx.thorns += v, "ward" => fx.ward += v, "burn" => fx.burn += v, "chill" => fx.chill += v, "vamp" => fx.vamp += v, "surge" => fx.surge += v, "exec" => fx.exec += v, "combo" => fx.combo += v, "mref" => fx.mref += v, "lvamp" => fx.lvamp += v,
                other => panic!("unknown item stat {other}") }
        }
        items.push(Item { cost: a[2].as_f64().unwrap(), cat: a[4].as_str().unwrap().to_string(), st: s, fx });
    }
    let mut lanes: [Vec<[f64; 2]>; 3] = Default::default();
    for (i, n) in LNAMES.iter().enumerate() { lanes[i] = raw.lanes[*n].clone(); }
    let bld_blue = raw.bld_blue.iter().map(|(k, l, t, x, z)| (k.as_bytes()[0], lane_idx(l), *t, *x, *z)).collect::<Vec<_>>();
    let mut mons: Vec<(String, MonDef)> = vec![];
    let mut names: Vec<&String> = raw.mon.keys().collect(); names.sort();
    for n in names {
        let a = &raw.mon[n]; let f = |i: usize| a[i].as_f64().unwrap();
        mons.push((n.clone(), MonDef { hp: f(0), dmg: f(1), range: f(2), rate: f(3), rad: f(4), spd: f(5), gold: f(6), xp: f(7), buff: a.get(8).and_then(|b| b.as_str()).map(|s| s.to_string()) }));
    }
    let mut camp_comp: HashMap<String, Vec<(usize, f64, f64)>> = HashMap::new();
    for (k, v) in &raw.camp_comp { camp_comp.insert(k.clone(), v.iter().map(|(n, ox, oz)| (mons.iter().position(|m| &m.0 == n).unwrap(), *ox, *oz)).collect()); }
    let dvj = &raw.dv; let g = |k: &str| dvj[k].as_f64().unwrap();
    let dv = Dv { t: [dvj["t"][0].as_f64().unwrap(), dvj["t"][1].as_f64().unwrap(), dvj["t"][2].as_f64().unwrap()], windup: g("windup"), speed: g("speed"), reach: g("reach"), buff_dur: g("buffDur"), buff_dmg: g("buffDmg"), stay: g("stay") };
    let (nex, fount, fr, lane_w) = (raw.nex, raw.fount, raw.fr, raw.lane_w);

    // ---- static map build (shared by every match) ----
    let mut grid = vec![0u8; GN * GN];
    for j in 0..GN { for i in 0..GN { let x = i as f64 * CS - GO + 1.0; let z = j as f64 * CS - GO + 1.0; if x.abs() > 146.0 || z.abs() > 146.0 { grid[j * GN + i] = 1; } } }
    let mut rocks: Vec<[f64; 3]> = vec![];
    let lane_list: [(&str, &Vec<[f64; 2]>); 3] = [("mid", &lanes[1]), ("top", &lanes[0]), ("bot", &lanes[2])];   // same key order as the JS object
    for (ln, poly) in lane_list.iter() {
        let half = lane_w / 2.0 + 2.4; let mut k: i64 = 0;
        for i in 0..poly.len() - 1 {
            let [ax, az] = poly[i]; let [bx, bz] = poly[i + 1]; let l = (bx - ax).hypot(bz - az); let n = ((l / 6.0 + 0.5).floor() as i64).max(1); let dx = (bx - ax) / l; let dz = (bz - az) / l;
            for s in 0..n {
                let px = ax + (bx - ax) * s as f64 / n as f64; let pz = az + (bz - az) * s as f64 / n as f64;
                for side in [-1i64, 1] {
                    if (k + if side > 0 { 3 } else { 0 }) % 8 >= 6 { continue; }
                    let x = px - dz * half * side as f64; let z = pz + dx * half * side as f64;
                    if (x - nex[0][0]).hypot(z - nex[0][1]) < 38.0 || (x - nex[1][0]).hypot(z - nex[1][1]) < 38.0 { continue; }
                    let mut bad = false;
                    for (o, p2) in lane_list.iter() { if o != ln && dist_poly(x, z, p2) < lane_w / 2.0 + 3.5 { bad = true; } }
                    if bad || x.abs() > 143.0 || z.abs() > 143.0 { continue; }
                    rocks.push([r1(x), r1(z), r1(3.1 + ((k * 7 + side * 3) % 5) as f64 * 0.16)]);
                }
                k += 1;
            }
        }
    }
    for [x, z, r] in &rocks {
        for j in cell_of(z - r - 1.0)..=cell_of(z + r + 1.0) { for i in cell_of(x - r - 1.0)..=cell_of(x + r + 1.0) {
            if i >= 0 && j >= 0 && (i as usize) < GN && (j as usize) < GN && (i as f64 * CS - GO + 1.0 - x).hypot(j as f64 * CS - GO + 1.0 - z) < r + 0.6 { grid[j as usize * GN + i as usize] = 1; }
        } }
    }
    let blocked_at = |grid: &Vec<u8>, x: f64, z: f64| -> bool { let (i, j) = (cell_of(x), cell_of(z)); i < 0 || j < 0 || i >= GN as i64 || j >= GN as i64 || grid[j as usize * GN + i as usize] == 1 };
    let mut bushes: Vec<[f64; 4]> = vec![]; let mut seen = std::collections::HashSet::new();
    for [x, z, r] in &raw.bush_half {
        for f in 0..4 {
            let p = [x.clone(), z.clone()];
            let q = match f { 0 => p, 1 => neg(p), 2 => ref2(p), _ => neg(ref2(p)) };
            let key = (q[0].round() as i64, q[1].round() as i64);
            if seen.insert(key) { bushes.push([q[0], q[1], *r, 0.0]); }
        }
    }
    let mut camps: Vec<(String, f64, f64)> = vec![];
    for (k, x, z) in &raw.camp_base {
        let mirror = raw.camp_mir[k].clone();
        for (kk, p) in [(k.clone(), [*x, *z]), (mirror, ref2([*x, *z]))] { camps.push((kk.clone(), p[0], p[1])); camps.push((kk, -p[0], -p[1])); }
    }
    camps.push(("dragon".into(), 45.0, 45.0)); camps.push(("drovalt".into(), -45.0, -45.0));
    // hiding groves: dense trees / stone clusters in the jungle (type 1 = trees, 2 = stones)
    {
        let mut a: i64 = 424242; let mut rn = || { a = (a * 16807) % 2147483647; a as f64 / 2147483647.0 };
        let mut list_n = 0; let mut tries = 0;
        while tries < 6000 && list_n < 6 {
            tries += 1;
            let x = (rn() * 2.0 - 1.0) * 135.0; let z = (rn() * 2.0 - 1.0) * 135.0; let r = 5.5 + rn() * 2.5; let ty = if list_n % 3 == 2 { 2.0 } else { 1.0 };
            if (x - z).abs() < 26.0 || (x + z).abs() < 18.0 || blocked_at(&grid, x, z) { continue; }
            let imgs = [[x, z], neg([x, z]), ref2([x, z]), neg(ref2([x, z]))]; let mut bad = false;
            for [px, pz] in imgs {
                if (px - nex[0][0]).hypot(pz - nex[0][1]) < 48.0 || (px - nex[1][0]).hypot(pz - nex[1][1]) < 48.0 { bad = true; }
                for poly in lane_list.iter() { if dist_poly(px, pz, poly.1) < lane_w / 2.0 + r + 4.0 { bad = true; } }
                for c in &camps { if (px - c.1).hypot(pz - c.2) < r + 10.0 { bad = true; } }
                for b in &bushes { if (px - b[0]).hypot(pz - b[1]) < b[2] + r + 4.0 { bad = true; } }
            }
            if bad { continue; } list_n += 1;
            for [px, pz] in imgs { bushes.push([px.round(), pz.round(), (r * 10.0).round() / 10.0, ty]); }
        }
    }
    // single hiding trees (type 3)
    {
        let mut a: i64 = 777001; let mut rn = || { a = (a * 16807) % 2147483647; a as f64 / 2147483647.0 };
        let (mut n, mut tries) = (0, 0);
        while tries < 30000 && n < 14 {
            tries += 1;
            let x = (rn() * 2.0 - 1.0) * 138.0; let z = (rn() * 2.0 - 1.0) * 138.0; let r = 3.2;
            if (x - z).abs() < 24.0 || (x + z).abs() < 14.0 || blocked_at(&grid, x, z) { continue; }
            let imgs = [[x, z], neg([x, z]), ref2([x, z]), neg(ref2([x, z]))]; let mut bad = false;
            for i in 0..4 {
                if bad { break; }
                let [px, pz] = imgs[i];
                if (px - nex[0][0]).hypot(pz - nex[0][1]) < 48.0 || (px - nex[1][0]).hypot(pz - nex[1][1]) < 48.0 || blocked_at(&grid, px, pz) { bad = true; }
                for poly in lane_list.iter() { if dist_poly(px, pz, poly.1) < lane_w / 2.0 + r + 3.5 { bad = true; } }
                for c in &camps { if (px - c.1).hypot(pz - c.2) < r + 9.0 { bad = true; } }
                for b in &bushes { if (px - b[0]).hypot(pz - b[1]) < b[2] + r + if b[3] == 3.0 { 9.0 } else { 3.5 } { bad = true; } }
                for j in i + 1..4 { if (px - imgs[j][0]).hypot(pz - imgs[j][1]) < 14.0 { bad = true; } }
            }
            if bad { continue; } n += 1;
            for [px, pz] in imgs { bushes.push([px.round(), pz.round(), r, 3.0]); }
        }
    }
    // ---- messages that never change ----
    let bush_json: Vec<Value> = bushes.iter().map(|b| if b[3] == 0.0 { json!([b[0], b[1], b[2]]) } else { json!([b[0], b[1], b[2], b[3]]) }).collect();
    let map_msg = json!({"lanes": {"mid": lanes[1], "top": lanes[0], "bot": lanes[2]}, "nex": nex, "fount": fount, "fr": fr, "rocks": rocks, "bushes": bush_json, "camps": camps.iter().map(|c| json!([c.0, c.1, c.2])).collect::<Vec<_>>(), "lw": lane_w});
    let sp_json: Vec<Value> = spells.iter().map(|x| { let sr = [x.splash, x.end_burst, x.aoe, x.land.as_ref().map(|l| l.r).unwrap_or(0.0), x.share].iter().cloned().find(|v| *v > 0.0).unwrap_or(0.0); json!({"n": x.n, "ic": x.ic, "k": match x.k { Ak::Line => "line", Ak::Circle => "circle", Ak::Trap => "trap", Ak::Bh => "bh", Ak::Flash => "flash", Ak::Shield => "shield" },
        "cd": x.cd, "mp": x.mp, "rng": x.rng, "r": x.r, "w": x.w, "dist": x.dist, "col": x.col, "d": x.d, "lv": x.lv(), "core": x.core, "torn": if x.torn > 0.0 { 1 } else { 0 },
        "n3": if x.cnt > 0.0 { x.cnt } else { 1.0 }, "spread": x.spread,
        "sr": sr, "ec": if x.echo > 0.0 { 1 } else { 0 }}) }).collect();
    let ch_json: Vec<Value> = raw.ch.iter().map(|c| json!({"n": c.n, "role": c.role, "col": c.col, "rng": c.rng, "ms": c.ms, "hp": c.hp[0], "ad": c.ad[0]})).collect();
    let defs = json!({"ch": ch_json, "sp": sp_json, "items": items_json});
    let ds = defs.to_string();
    let defs_msg = format!("{{\"t\":\"defs\",{}", &ds[1..]);
    spells.shrink_to_fit();
    Data { ch: raw.ch, spells, items, items_json, bot_build: raw.bot_build, lane_w, lanes, nex, fount, fr, bld_blue, mons, camp_comp, camp_resp: raw.camp_resp, camp_first: raw.camp_first, dv, rocks, bushes, camps, grid, map_msg, defs_msg }
}

// ------------------------------------------------------------------ walking helpers
pub fn blocked_cell(i: i64, j: i64) -> bool { i < 0 || j < 0 || i >= GN as i64 || j >= GN as i64 || data().grid[j as usize * GN + i as usize] == 1 }
pub fn blocked_at(x: f64, z: f64) -> bool { blocked_cell(cell_of(x), cell_of(z)) }
pub fn line_clear(ax: f64, az: f64, bx: f64, bz: f64) -> bool {
    let l = (bx - ax).hypot(bz - az); let n = (l / 1.0).ceil() as i64;
    for i in 1..=n { let t = i as f64 / n as f64; if blocked_at(ax + (bx - ax) * t, az + (bz - az) * t) { return false; } }
    true
}
pub fn nearest_free(i: i64, j: i64) -> Option<(i64, i64)> {
    for r in 0..12i64 { for dj in -r..=r { for di in -r..=r { if di.abs().max(dj.abs()) == r && !blocked_cell(i + di, j + dj) { return Some((i + di, j + dj)); } } } }
    None
}

thread_local! {
    // Reused scratch buffers (stamped, so they never need clearing): A* runs a lot and must not allocate.
    static SCRATCH: std::cell::RefCell<Scratch> = std::cell::RefCell::new(Scratch { g: vec![0.0; GN * GN], from: vec![0; GN * GN], stamp: vec![0; GN * GN], cur: 0, open: Vec::with_capacity(2048) });
}
struct Scratch { g: Vec<f64>, from: Vec<u32>, stamp: Vec<u32>, cur: u32, open: Vec<(f64, u32)> }

/// A* on the 2 m grid with string pulling. The binary heap is a line-for-line port of the Node one so that
/// bots and players follow exactly the same paths as before.
pub fn find_path(sx: f64, sz: f64, gx: f64, gz: f64) -> Vec<[f64; 2]> {
    if line_clear(sx, sz, gx, gz) { return vec![[gx, gz]]; }
    let (si, sj) = (cell_of(sx), cell_of(sz)); let (mut gi, mut gj) = (cell_of(gx), cell_of(gz));
    if blocked_cell(gi, gj) { match nearest_free(gi, gj) { Some(f) => { gi = f.0; gj = f.1; } None => return vec![] } }
    let gn = GN as i64;
    let key = |i: i64, j: i64| (j * gn + i) as usize;
    let h = |i: i64, j: i64| { let dx = (i - gi).abs() as f64; let dj = (j - gj).abs() as f64; dx.max(dj) + 0.414 * dx.min(dj) };
    fn push(open: &mut Vec<(f64, u32)>, f: f64, k: u32) { open.push((f, k)); let mut c = open.len() - 1; while c > 0 { let p = (c - 1) >> 1; if open[p].0 <= open[c].0 { break; } open.swap(p, c); c = p; } }
    fn pop(open: &mut Vec<(f64, u32)>) -> (f64, u32) {
        let top = open[0]; let last = open.pop().unwrap();
        if !open.is_empty() { open[0] = last; let mut c = 0; loop { let l = c * 2 + 1; let r = l + 1; let mut m = c; if l < open.len() && open[l].0 < open[m].0 { m = l; } if r < open.len() && open[r].0 < open[m].0 { m = r; } if m == c { break; } open.swap(m, c); c = m; } }
        top
    }
    let sk = key(si, sj);
    let pts: Option<Vec<[f64; 2]>> = SCRATCH.with(|sc| {
        let sc = &mut *sc.borrow_mut();
        sc.cur = sc.cur.wrapping_add(1); if sc.cur == 0 { sc.stamp.iter_mut().for_each(|v| *v = 0); sc.cur = 1; }
        let cur = sc.cur; sc.open.clear();
        sc.g[sk] = 0.0; sc.stamp[sk] = cur; push(&mut sc.open, h(si, sj), sk as u32);
        let mut found = false; let mut it = 0;
        while !sc.open.is_empty() && it < 6000 {
            it += 1;
            let (_, k) = pop(&mut sc.open); let ci = k as i64 % gn; let cj = k as i64 / gn;
            if ci == gi && cj == gj { found = true; break; }
            let gk = sc.g[k as usize];
            for dj in -1..=1i64 { for di in -1..=1i64 {
                if di == 0 && dj == 0 { continue; }
                let (ni, nj) = (ci + di, cj + dj); if blocked_cell(ni, nj) { continue; }
                if di != 0 && dj != 0 && (blocked_cell(ci + di, cj) || blocked_cell(ci, cj + dj)) { continue; }
                let nk = key(ni, nj); let ng = gk + if di != 0 && dj != 0 { 1.414 } else { 1.0 };
                if sc.stamp[nk] == cur && sc.g[nk] <= ng { continue; }
                sc.g[nk] = ng; sc.stamp[nk] = cur; sc.from[nk] = k; push(&mut sc.open, ng + h(ni, nj), nk as u32);
            } }
        }
        if !found { return None; }
        let mut pts: Vec<[f64; 2]> = vec![]; let mut k = key(gi, gj);
        while k != sk { pts.push([(k as i64 % gn) as f64 * CS - GO + 1.0, (k as i64 / gn) as f64 * CS - GO + 1.0]); k = sc.from[k] as usize; }
        pts.reverse(); Some(pts)
    });
    let Some(pts) = pts else { return vec![] };
    let mut out: Vec<[f64; 2]> = vec![]; let (mut cx, mut cz) = (sx, sz); let mut i = 0;   // string pulling
    while i < pts.len() {
        let mut j = pts.len() - 1; while j > i && !line_clear(cx, cz, pts[j][0], pts[j][1]) { j -= 1; }
        out.push(pts[j]); cx = pts[j][0]; cz = pts[j][1]; i = j + 1;
    }
    if !blocked_at(gx, gz) && !out.is_empty() { let l = out.len(); out[l - 1] = [gx, gz]; }
    out
}

/// Move `x/z` by `d` along (dx,dz), sliding along walls. Returns false when completely blocked.
pub fn step_move(x: &mut f64, z: &mut f64, dx: f64, dz: f64, d: f64) -> bool {
    let (nx, nz) = (*x + dx * d, *z + dz * d);
    if !blocked_at(nx, nz) { *x = nx; *z = nz; return true; }
    if !blocked_at(nx, *z) { *x = nx; return true; }
    if !blocked_at(*x, nz) { *z = nz; return true; }
    false
}
