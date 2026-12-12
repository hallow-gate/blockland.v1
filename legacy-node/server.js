// Blockland shared-world server (Node.js + ws)
// Two modes per room (max 20 players each):
//   surv  = original night-survival world
//   magic = Magic Arena (spells, potions, mana, PvP)
// Reconnect safety: every client sends a session id (?sid=...). A returning client
// takes over its old player instead of creating a duplicate, dead sockets are
// detected by heartbeat, and a dropped player is hidden immediately and only
// removed after a short grace period.
const http = require('http');
const { WebSocketServer } = require('ws');

const MAX = 20, SPEED = +process.env.SPEED || 1;   // SPEED only for testing
const GRACE = 12000;                                // ms a dropped player may come back
const ZC = [0, -7], ZR = 9;
const dayLen = r => Math.max(35, 80 - r * 4), nightLen = r => 40 + r * 4;

// same terrain function as the client
function H(x, z) {
  const d = Math.hypot(x, z);
  const hill = Math.sin(x*.03)*6 + Math.cos(z*.035)*6 + Math.sin((x+z)*.07)*3 + Math.sin(x*.13)*Math.cos(z*.11)*1.2 + Math.max(0, Math.sin(x*.012+1)*Math.cos(z*.014))*14;
  const m = Math.min(1, Math.max(0, (d-12)/30));
  return hill*m + 1.5 + (d > 170 ? -(d-170)*.4 : 0);
}
function gen(n, minH, minD, range) {
  const a = [];
  while (a.length < n) {
    const x = (Math.random()-.5)*range, z = (Math.random()-.5)*range;
    if (H(x, z) < minH || Math.hypot(x, z) < minD || Math.hypot(x, z) > 175) continue;
    a.push([+x.toFixed(1), +z.toFixed(1)]);
  }
  return a;
}
const num = (v, lim) => { v = +v; return Number.isFinite(v) ? Math.max(-lim, Math.min(lim, v)) : 0; };
const r2 = v => Math.round(v * 100) / 100;
const isOn = p => !!(p.ws && p.ws.readyState === 1);
const live = p => p.joined && !p.dead && isOn(p);

function segDist(ax, ay, az, bx, by, bz, px, py, pz) {
  const vx = bx-ax, vy = by-ay, vz = bz-az, l2 = vx*vx + vy*vy + vz*vz;
  let t = l2 ? ((px-ax)*vx + (py-ay)*vy + (pz-az)*vz) / l2 : 0; t = t < 0 ? 0 : t > 1 ? 1 : t;
  return Math.hypot(ax+vx*t-px, ay+vy*t-py, az+vz*t-pz);
}
function segHit(p, ax, ay, az, bx, by, bz, rad) {
  for (const cy of [1, 2.4, 3.6]) if (segDist(ax, ay, az, bx, by, bz, p.x, p.y+cy, p.z) <= rad + 1) return true;
  return false;
}

// ===== spells (index order matches the client's spell bar: keys 1-9, 0) =====
// ===== solid obstacles =====
// Trees and rocks: replicate the client's seeded generator exactly (same seed, same call order),
// so the server knows where every tree/rock the client draws really is.
// o = [x, z, hitRadius, height, kind]  kind: t=tree, w=wall/stone, c=crystal, f=fountain
const SURV_OBS = (() => {
  const O = []; let seed = 7; const rnd = () => (seed = (seed * 16807) % 2147483647) / 2147483647;
  for (let i = 0; i < 260; i++) {
    const x = (rnd()-.5)*340, z = (rnd()-.5)*340, h = H(x, z);
    if (Math.hypot(x, z) < 14 || h < 1 || h > 10) continue;
    const s = .8 + rnd()*.8; O.push([x, z, .95*s, 7.5*s, 't']);
  }
  for (let i = 0; i < 80; i++) {
    const x = (rnd()-.5)*340, z = (rnd()-.5)*340, h = H(x, z);
    if (Math.hypot(x, z) < 14 || h < .5) continue;
    const s = .6 + rnd()*1.6; rnd(); O.push([x, z, 1.1*s, 1.6*s + .3, 'w']);
  }
  return O;
})();
// Magic Arena scenery is generated here once and sent to every client, so everybody sees the same walls.
const DECO = (() => {
  const D = { cr: [], pl: [], ar: [], wm: [], isl: [] }, ob = [];
  const spot = (a, b, c) => { for (;;) { const x = (Math.random()-.5)*340, z = (Math.random()-.5)*340, d = Math.hypot(x, z); if (d < a || d > b || H(x, z) < c) continue; return [+x.toFixed(1), +z.toFixed(1)]; } };
  for (let i = 0; i < 40; i++) { const [x, z] = spot(18, 175, .8); D.cr.push([x, z]); ob.push([x, z, 1.7, 4.5, 'c']); }
  for (let i = 0; i < 14; i++) { const a = i/14*6.283, x = +(Math.cos(a)*30).toFixed(1), z = +(Math.sin(a)*30 - 7).toFixed(1), hh = i % 3 ? 8 : 4.5; D.pl.push([x, z, hh]); ob.push([x, z, 1.2, hh + 1, 'w']); }
  for (let i = 0; i < 14; i++) { const [x, z] = spot(40, 170, 1), hh = +(4 + Math.random()*5).toFixed(1); D.pl.push([x, z, hh]); ob.push([x, z, 1.2, hh + 1, 'w']); }
  for (let i = 0; i < 4; i++) {
    const [x, z] = spot(60, 120, 1.5), ang = Math.atan2(-x, -z); D.ar.push([x, z]);
    for (const s of [-1, 1]) ob.push([x + s*4*Math.cos(ang), z - s*4*Math.sin(ang), 1.2, 10.5, 'w']);
  }
  for (let i = 0; i < 3; i++) { const [x, z] = spot(35, 150, 2); D.wm.push([x, z, +(Math.random()*6).toFixed(2)]); ob.push([x, z, 3.2, 12.5, 'w']); }
  for (let i = 0; i < 6; i++) { const [x, z] = spot(30, 160, 1), r = +(6 + Math.random()*5).toFixed(1); D.isl.push([x, z, r, +(H(x, z) + 26 + Math.random()*22).toFixed(1)]); }
  ob.push([0, 0, 5.6, 8, 'f']);
  return { spec: D, ob };
})();
const OBS = SURV_OBS.concat(DECO.ob);
const clearOf = (x, z, m) => { for (const o of OBS) if (Math.hypot(x - o[0], z - o[1]) < o[2] + m) return false; return true; };
function freeSpot(minH, minD, range, m) {
  for (let i = 0; i < 300; i++) { const q = gen(1, minH, minD, range)[0]; if (clearOf(q[0], q[1], m)) return q; }
  return gen(1, minH, minD, range)[0];
}

const SP = [
  { n: 'Fireball',    k: 'proj',   cost: 14, cd: .7,  v: 34, dmg: 20, splash: 4.2, life: 95, r: .7 },
  { n: 'Prism Beam',  k: 'beam',   cost: 45, cd: 7,   delay: .8, len: 85, w: 2.4, dmg: 42 },
  { n: 'Water Orb',   k: 'proj',   cost: 10, cd: .45, v: 30, dmg: 12, slow: 2.5, life: 70, r: .7 },
  { n: 'Arcane Trap', k: 'trap',   cost: 22, cd: 3,   range: 30, arm: 1, rad: 3.2, dmg: 16, root: 2.2, life: 45 },
  { n: 'Thunder',     k: 'zone',   cost: 26, cd: 4,   range: 60, delay: 1, rad: 4.5, dmg: 32 },
  { n: 'Frost Shards',k: 'proj',   cost: 18, cd: 1.6, v: 44, dmg: 8, slow: 2, life: 60, r: .5, n3: 3, spread: .13 },
  { n: 'Wind Blink',  k: 'blink',  cost: 15, cd: 3.5, dist: 20 },
  { n: 'Aegis',       k: 'shield', cost: 25, cd: 9,   abs: 45, dur: 6 },
  { n: 'Gust',        k: 'proj',   cost: 12, cd: 1.2, v: 40, dmg: 5, kb: 24, life: 55, r: .8 },
  { n: 'Meteor',      k: 'zone',   cost: 60, cd: 16,  range: 70, delay: 1.8, rad: 8, dmg: 55, kb: 26 },
  // Tornado: walks along the ground like a person, 0 damage, catches the first enemy and twirls them
  { n: 'Tornado',     k: 'torn',   cost: 30, cd: 9,   v: 11, life: 70, r: 1.7, twirl: 2 },
  // Black Hole: flat gravity well. 50 dmg over 5s in the event horizon, 80 over 5s in the singularity.
  // Unlocks 3 minutes after joining, 4 minute cooldown.
  { n: 'Black Hole',  k: 'bh',     cost: 70, cd: 240, range: 55, rad: 11, core: 2.8, life: 5, fade: 2, dEdge: 10, dCore: 16, lock: process.env.BH_LOCK_S != null ? +process.env.BH_LOCK_S : 180 },
];

class Room {
  constructor(id, mode) {
    this.id = id; this.mode = mode; this.players = new Map();
    if (mode === 'magic') {
      this.born = Date.now(); this.t = 0; this.nid = 1; this.pj = []; this.bm = []; this.zn = []; this.tn = []; this.bh = []; this.tr = []; this.sb = []; this.sbT = -9;
      this.pots = Array.from({ length: 32 }, (_, i) => { const q = freeSpot(1, 6, 330, 3.5); return { x: q[0], z: q[1], k: i % 2 ? 'm' : 'l', on: 1, t: 0 }; });
    } else {
      this.items = { c: gen(40, .8, 8, 300), a: gen(30, 1, 6, 320), w: gen(24, 1, 12, 320) };
      this.reset();
    }
  }
  // ---------- shared ----------
  send(o, except) { const s = JSON.stringify(o); for (const p of this.players.values()) if (p !== except && isOn(p)) p.ws.send(s); }
  to(id, o) { const p = this.players.get(id); if (p && isOn(p)) p.ws.send(JSON.stringify(o)); }
  ev(x, b, c) { this.send({ t: 'ev', x, b, c }); }
  tick(dt) { return this.mode === 'magic' ? this.tickMagic(dt) : this.tickSurv(dt); }
  broadcast() { return this.mode === 'magic' ? this.broadcastM() : this.broadcastS(); }

  // ---------- survival (original logic) ----------
  reset() {
    this.phase = 'day'; this.round = 1; this.pt = 0; this.fuel = 100; this.fs = 'on'; this.nextOut = 1e9; this.fsT = 0;
    this.flash = 0; this.mons = []; this.mid = 1; this.taken = { c: new Set(), a: new Set(), w: new Set() };
    for (const p of this.players.values()) p.dead = false;
  }
  fireOn() { return this.fuel > 0 && this.fs !== 'out'; }
  alive() { return [...this.players.values()].filter(live); }
  relight() { this.fs = 'on'; this.nextOut = this.round >= 4 && this.pt < nightLen(this.round) - 15 ? this.pt + 8 + Math.random()*10 : 1e9; }
  startNight(al) {
    this.phase = 'night'; this.pt = 0; this.fs = 'on'; this.fsT = 0; this.flash = 2;
    this.nextOut = nightLen(this.round) * (.25 + Math.random()*.4);
    const n = 1 + Math.ceil(this.round / 2);
    for (let i = 0; i < n; i++) {
      const o = al.length ? al[Math.floor(Math.random()*al.length)] : { x: 0, z: 0 };
      const a = Math.random()*6.28, r = 40 + Math.random()*15;
      let x = o.x + Math.cos(a)*r, z = o.z + Math.sin(a)*r; const k = Math.hypot(x, z);
      if (k > 180) { x *= 180/k; z *= 180/k; }
      this.mons.push({ id: this.mid++, x, z, spd: 4.5 + this.round*.95 + Math.random()*.8 });
    }
  }
  dawn() {
    this.round++; this.phase = 'day'; this.pt = 0; this.fuel = 100; this.fs = 'on'; this.nextOut = 1e9; this.mons = [];
    this.taken = { c: new Set(), a: new Set(), w: new Set() };
    for (const p of this.players.values()) p.dead = false;
  }
  tickSurv(dt) {
    const al = this.alive(); this.pt += dt; this.flash = Math.max(0, this.flash - dt);
    if (this.phase === 'day') { if (this.pt >= dayLen(this.round)) this.startNight(al); return; }
    if (this.pt >= nightLen(this.round)) {
      if (this.round >= 10) { this.ev('🏆 The whole world survived all 10 nights! Starting over…', 1, '#fc3'); this.reset(); }
      else this.dawn();
      return;
    }
    if (this.fuel > 0) {
      if (this.fs === 'on' && this.pt >= this.nextOut) { this.fs = 'warn'; this.fsT = 1.6; }
      else if (this.fs === 'warn') { this.fsT -= dt; if (this.fsT <= 0) { this.fs = 'out'; this.fsT = 25; } }
      else if (this.fs === 'out') { this.fsT -= dt; if (this.fsT <= 0) this.relight(); }
      if (this.fireOn() && al.some(p => Math.hypot(p.x-ZC[0], p.z-ZC[1]) < ZR)) this.fuel = Math.max(0, this.fuel - dt*(2 + this.round*.5));
    }
    for (const m of this.mons) {
      let t = null, bd = 1e9;
      for (const p of al) { const d = Math.hypot(p.x-m.x, p.z-m.z); if (d < bd) { bd = d; t = p; } }
      if (t) { const d = bd || 1, s = m.spd * (this.flash > 0 ? .3 : 1) * dt; m.x += (t.x-m.x)/d*s; m.z += (t.z-m.z)/d*s; }
      if (this.fireOn()) {
        const ex = m.x-ZC[0], ez = m.z-ZC[1], ed = Math.hypot(ex, ez) || 1;
        if (ed < ZR + 2.6) { m.x = ZC[0] + ex/ed*(ZR+2.6); m.z = ZC[1] + ez/ed*(ZR+2.6); }
      }
    }
    if (!al.length && [...this.players.values()].some(p => p.joined && isOn(p))) {
      this.ev('💀 Everyone fell! The world resets…', 1, '#f55'); this.reset();
    }
  }
  broadcastS() {
    const all = [...this.players.values()].filter(isOn), joined = all.filter(p => p.joined);
    const vis = joined.filter(p => !p.dead).map(p => ({ id: p.id, n: p.n, c: p.c, x: p.x, y: p.y, z: p.z, r: p.r, m: p.m }));
    const W = { ph: this.phase, rd: this.round, pt: +this.pt.toFixed(2), fu: +this.fuel.toFixed(1), fs: this.fs, fl: +this.flash.toFixed(2), on: joined.length, al: vis.length };
    const M = this.mons.map(m => [m.id, +m.x.toFixed(2), +m.z.toFixed(2)]);
    for (const p of all) p.ws.send(JSON.stringify({ t: 'w', p: vis.filter(q => q.id !== p.id), w: W, m: M }));
  }

  // ---------- magic arena ----------
  spawnPt() { return freeSpot(1.5, 15, 260, 2.5); }
  respawn(p) {
    const [x, z] = this.spawnPt();
    p.dead = false; p.hp = 100; p.mana = 100; p.sh = 0; p.shT = 0; p.slow = 0; p.root = 0; p.burn = 0; p.inv = 2.5; p.tw = 0; p.twI = 0; p.bhA = 0;
    p.x = x; p.z = z; p.y = H(x, z) + .1; p.tg = 0;
    this.to(p.id, { t: 'fx', k: 'resp', x, z });
  }
  dmg(p, amt, by, sn, quiet) {
    if (p.dead || p.inv > 0 || amt <= 0) return;
    const a0 = amt, shielded = p.sh > 0;
    if (p.sh > 0) { const a = Math.min(p.sh, amt); p.sh -= a; amt -= a; if (p.sh <= .01) { p.sh = 0; p.shT = 0; } }
    if (amt > 0) { p.hp -= amt; p.lh = by; }
    if (!quiet) {
      this.to(by, { t: 'dm', id: p.id, a: Math.round(a0), s: shielded && amt <= 0 ? 1 : 0, x: r2(p.x), y: r2(p.y + 4.6), z: r2(p.z) });
      this.to(p.id, { t: 'hurt', a: Math.round(a0), by });
    }
    if (p.hp <= 0) this.kill(p, by, sn);
  }
  kill(p, by, sn) {
    p.dead = true; p.respT = 4; p.hp = 0; p.d++; p.sh = 0; p.shT = 0; p.burn = 0; p.slow = 0; p.root = 0; p.tg = 0; p.tw = 0; p.bhA = 0;
    const k = this.players.get(by);
    if (k && k !== p) {
      k.k++; k.streak++; k.hp = Math.min(100, k.hp + 20); k.mana = Math.min(100, k.mana + 25);
      this.ev('💀 ' + p.n + ' was destroyed by ' + k.n + ' (' + sn + ')');
      if (k.streak >= 3) this.ev('🔥 ' + k.n + ' is on a ' + k.streak + ' kill streak!', 1, '#fc3');
    } else this.ev('💀 ' + p.n + ' fizzled out');
    p.streak = 0;
    this.to(p.id, { t: 'dead', by: k ? k.id : 0 });
  }
  kb(p, dx, dz, f, up) {
    const l = Math.hypot(dx, dz) || 1;
    this.to(p.id, { t: 'fx', k: 'kb', x: +(dx/l*f).toFixed(1), z: +(dz/l*f).toFixed(1), y: up || 0 });
  }
  cast(p, m) {
    if (p.dead || !p.joined) return;
    const i = m.s | 0, S = SP[i]; if (!S) return;
    const now = Date.now();
    if (now < (p.cd[i] || 0)) return;
    if (p.mana < S.cost) { this.to(p.id, { t: 'nm' }); return; }
    let dx = num(m.dx, 1), dy = num(m.dy, 1), dz = num(m.dz, 1); const dl = Math.hypot(dx, dy, dz);
    if (dl < .1) return; dx /= dl; dy /= dl; dz /= dl;
    if (S.k === 'torn' && Math.hypot(dx, dz) < .05) return;      // aimed straight up/down: no direction to roll in
    p.mana -= S.cost; p.cd[i] = now + S.cd*1000 - 80; p.sp = i;
    const ox = p.x + dx*1.2, oz = p.z + dz*1.2, oy = Math.max(p.y + 2.8 + dy*1.2, H(ox, oz) + .3);
    const ground = () => {
      let ax = num(m.ax, 250), az = num(m.az, 250); const hx = ax - p.x, hz = az - p.z, hd = Math.hypot(hx, hz);
      if (hd > S.range) { ax = p.x + hx/hd*S.range; az = p.z + hz/hd*S.range; }
      const k = Math.hypot(ax, az); if (k > 185) { ax *= 185/k; az *= 185/k; }
      return [ax, az];
    };
    if (S.k === 'proj') {
      const n = S.n3 || 1, a = [];
      for (let j = 0; j < n; j++) {
        let ddx = dx, ddz = dz;
        if (n > 1) { const ang = (j - (n-1)/2) * S.spread, c = Math.cos(ang), s = Math.sin(ang); ddx = dx*c - dz*s; ddz = dx*s + dz*c; }
        const id = this.nid++;
        this.pj.push({ id, s: i, o: p.id, x: ox, y: oy, z: oz, dx: ddx, dy, dz: ddz, life: S.life });
        a.push([id, +ddx.toFixed(3), +dy.toFixed(3), +ddz.toFixed(3)]);
      }
      this.send({ t: 'pj', o: p.id, s: i, x: r2(ox), y: r2(oy), z: r2(oz), v: S.v, a });
    } else if (S.k === 'beam') {
      const id = this.nid++;
      const sk = (m.sk === 1 || m.sk === 2) ? m.sk : 0;
      this.bm.push({ id, s: i, o: p.id, x: ox, y: oy, z: oz, dx, dy, dz, t: S.delay });
      this.send({ t: 'bm', id, o: p.id, x: r2(ox), y: r2(oy), z: r2(oz), dx: +dx.toFixed(3), dy: +dy.toFixed(3), dz: +dz.toFixed(3), d: S.delay, len: S.len, w: S.w, sk });
    } else if (S.k === 'trap') {
      const [ax, az] = ground();
      const mine = this.tr.filter(t => t.o === p.id);
      if (mine.length >= 3) { const old = mine[0]; this.tr = this.tr.filter(t => t !== old); this.send({ t: 'tx', id: old.id }); }
      const id = this.nid++;
      this.tr.push({ id, o: p.id, x: ax, z: az, y: H(ax, az), arm: S.arm, life: S.life });
      this.send({ t: 'tr', id, o: p.id, x: r2(ax), z: r2(az), arm: S.arm });
    } else if (S.k === 'zone') {
      const [ax, az] = ground(), id = this.nid++;
      this.zn.push({ id, s: i, o: p.id, x: ax, z: az, t: S.delay });
      this.send({ t: 'zn', id, s: i, o: p.id, x: r2(ax), z: r2(az), d: S.delay, r: S.rad });
    } else if (S.k === 'torn') {
      const hl = Math.hypot(dx, dz), ux = dx/hl, uz = dz/hl, id = this.nid++;
      for (const t of this.tn.filter(t => t.o === p.id)) this.tnEnd(t, 0);          // one tornado per caster
      const sx = p.x + ux*2.6, sz = p.z + uz*2.6;
      this.tn.push({ id, o: p.id, x: sx, z: sz, dx: ux, dz: uz, run: 0, st: 0, vic: 0, t: 0 });
      this.send({ t: 'tn0', id, o: p.id, x: r2(sx), z: r2(sz), dx: +ux.toFixed(3), dz: +uz.toFixed(3) });
    } else if (S.k === 'bh') {
      const [ax, az] = ground(), id = this.nid++;
      p.bu = 1; this.bh.push({ id, o: p.id, x: ax, z: az, age: 0 });
      this.send({ t: 'bh', id, o: p.id, x: r2(ax), z: r2(az), r: S.rad, c: S.core, life: S.life, fade: S.fade });
    } else if (S.k === 'blink') {
      const hl = Math.hypot(dx, dz);
      this.send({ t: 'cs', o: p.id, s: i, x: r2(p.x), y: r2(p.y), z: r2(p.z) });
      this.to(p.id, { t: 'fx', k: 'blink', x: hl > .2 ? +(dx/hl).toFixed(3) : 0, z: hl > .2 ? +(dz/hl).toFixed(3) : 0, d: S.dist });
    } else if (S.k === 'shield') {
      p.sh = S.abs; p.shT = S.dur;
      this.send({ t: 'cs', o: p.id, s: i, x: r2(p.x), y: r2(p.y), z: r2(p.z) });
    }
  }
  tnEnd(t, hit) {
    this.tn = this.tn.filter(q => q !== t);
    if (t.vic) { const v = this.players.get(t.vic); if (v) { v.tw = 0; v.twI = 1.6; } }
    this.send({ t: 'tnx', id: t.id, x: r2(t.x), z: r2(t.z), h: hit ? 1 : 0 });
  }
  // first tree / wall / crystal the projectile's path crosses this tick (segment vs. vertical cylinder)
  obsHit(ax, ay, az, bx, by, bz, pr) {
    const vx = bx-ax, vz = bz-az, l2 = vx*vx + vz*vz, ln = Math.sqrt(l2) || 1; let best = null, bt = 2;
    const reach = ln + 8;
    for (const o of OBS) {
      if (Math.abs(o[0]-ax) > reach || Math.abs(o[1]-az) > reach) continue;
      const rr = o[2] + pr*.5;
      let t = l2 ? ((o[0]-ax)*vx + (o[1]-az)*vz) / l2 : 0; t = t < 0 ? 0 : t > 1 ? 1 : t;
      const dd = Math.hypot(ax + vx*t - o[0], az + vz*t - o[1]); if (dd >= rr) continue;
      const te = Math.max(0, t - Math.sqrt(rr*rr - dd*dd) / ln), y = ay + (by-ay)*te, g0 = H(o[0], o[1]);
      if (y < g0 - .5 || y > g0 + o[3]) continue;
      if (te < bt) { bt = te; best = { x: ax + vx*te, y, z: az + vz*te, o }; }
    }
    return best;
  }
  impact(q, S, hit, x, y, z, ex) {
    const by = q.o, ob = ex && ex.ob;
    this.send({ t: 'px', id: q.id, s: q.s, x: r2(x), y: r2(y), z: r2(z), h: hit ? 1 : 0, k: hit ? 'p' : (ex ? ex.k : 'g'),
      ob: ob ? [ob[0], ob[1], +ob[2].toFixed(2), +ob[3].toFixed(2), ob[4]] : undefined });
    if (S.splash) {
      for (const p of this.players.values()) {
        if (!live(p) || p.id === by) continue;
        const d = Math.hypot(p.x - x, p.y + 2.4 - y, p.z - z);
        if (p === hit) this.dmg(p, S.dmg, by, S.n);
        else if (d < S.splash + .8) this.dmg(p, S.dmg * .6 * (1 - d / (S.splash + .8)), by, S.n);
        else continue;
        if (!p.dead) { p.burn = 3; p.burnBy = by; }
      }
    } else if (hit) {
      this.dmg(hit, S.dmg, by, S.n);
      if (!hit.dead) {
        if (S.slow) hit.slow = Math.max(hit.slow, S.slow);
        if (S.kb) this.kb(hit, q.dx, q.dz, S.kb, 9);
      }
    }
  }
  tickMagic(dt) {
    this.t += dt;
    // players
    for (const p of this.players.values()) {
      if (!p.joined) continue;
      if (p.inv > 0) p.inv -= dt;
      if (!isOn(p)) continue;
      if (p.dead) { p.respT -= dt; if (p.respT <= 0) this.respawn(p); continue; }
      p.mana = Math.min(100, p.mana + dt * 5);
      if (p.shT > 0) { p.shT -= dt; if (p.shT <= 0) p.sh = 0; }
      if (p.slow > 0) p.slow -= dt;
      if (p.root > 0) p.root -= dt;
      if (p.burn > 0) { p.burn -= dt; this.dmg(p, 3 * dt, p.burnBy, 'Burning', true); }
      if (p.tw > 0) p.tw -= dt;
      if (p.twI > 0) p.twI -= dt;
      if (p.bhA > 0 && this.t - (p.bhF || 0) >= .5) { const a = p.bhA; p.bhA = 0; p.bhF = this.t; this.dmg(p, a, p.bhBy, 'Black Hole'); }
    }
    // tornadoes: roll along the ground like a walker; the first enemy they touch is lifted and twirled
    const TN = SP[10];
    for (let i = this.tn.length - 1; i >= 0; i--) {
      const t = this.tn[i];
      if (t.st === 1) {
        const v = this.players.get(t.vic); t.t -= dt;
        if (!v || !live(v) || t.t <= 0) { this.tnEnd(t, 1); continue; }
        t.x = v.x; t.z = v.z; continue;
      }
      const st = TN.v * dt, nx = t.x + t.dx*st, nz = t.z + t.dz*st, g0 = H(t.x, t.z), g1 = H(nx, nz);
      let hit = null;
      for (const p of this.players.values()) if (p.id !== t.o && live(p) && !(p.inv > 0) && !(p.tw > 0) && !(p.twI > 0) && Math.hypot(p.x - nx, p.z - nz) < TN.r + .9 && Math.abs(p.y - g1) < 4.5) { hit = p; break; }
      if (hit) {
        t.st = 1; t.vic = hit.id; t.t = TN.twirl; t.x = hit.x; t.z = hit.z; hit.tw = TN.twirl;
        this.to(hit.id, { t: 'fx', k: 'tw', d: TN.twirl });
        this.send({ t: 'tnh', id: t.id, v: hit.id });
        continue;
      }
      t.run += st;
      if ((g1 - g0) / st > 1.3 || this.obsHit(t.x, g0 + 1, t.z, nx, g1 + 1, nz, TN.r * .6) || Math.hypot(nx, nz) > 188 || t.run > TN.life) { this.tnEnd(t, 0); continue; }
      t.x = nx; t.z = nz;
    }
    // black holes: pull is applied client-side from the same centre; damage is decided here
    const BH = SP[11];
    for (let i = this.bh.length - 1; i >= 0; i--) {
      const b = this.bh[i]; b.age += dt;
      if (b.age >= BH.life) { this.bh.splice(i, 1); this.send({ t: 'bhx', id: b.id }); continue; }
      const gy = H(b.x, b.z);
      for (const p of this.players.values()) {
        if (!live(p) || p.id === b.o || Math.abs(p.y - gy) > 7) continue;
        const d = Math.hypot(p.x - b.x, p.z - b.z); if (d > BH.rad) continue;
        p.bhA = (p.bhA || 0) + (d < BH.core ? BH.dCore : BH.dEdge) * dt; p.bhBy = b.o;
      }
    }
    // projectiles
    for (let i = this.pj.length - 1; i >= 0; i--) {
      const q = this.pj[i], S = SP[q.s], st = S.v * dt;
      const bx = q.x + q.dx*st, by = q.y + q.dy*st, bz = q.z + q.dz*st;
      let hit = null;
      for (const p of this.players.values()) if (p.id !== q.o && live(p) && segHit(p, q.x, q.y, q.z, bx, by, bz, S.r)) { hit = p; break; }
      const gy = H(bx, bz);
      if (hit) { this.pj.splice(i, 1); this.impact(q, S, hit, hit.x, hit.y + 2.4, hit.z); continue; }
      const oh = this.obsHit(q.x, q.y, q.z, bx, by, bz, S.r);        // trees, walls, pillars stop spells
      if (oh) { this.pj.splice(i, 1); this.impact(q, S, null, oh.x, oh.y, oh.z, { k: oh.o[4], ob: oh.o }); continue; }
      if (by < gy + .1 || Math.hypot(bx, bz) > 200) { this.pj.splice(i, 1); this.impact(q, S, null, bx, Math.max(by, gy), bz, { k: by < gy + .1 ? 'g' : 'a' }); continue; }
      q.x = bx; q.y = by; q.z = bz; q.life -= st;
      if (q.life <= 0) { this.pj.splice(i, 1); this.impact(q, S, null, bx, by, bz, { k: 'a' }); }
    }
    // beams
    for (let i = this.bm.length - 1; i >= 0; i--) {
      const b = this.bm[i]; b.t -= dt; if (b.t > 0) continue;
      this.bm.splice(i, 1);
      const S = SP[b.s], ex = b.x + b.dx*S.len, ey = b.y + b.dy*S.len, ez = b.z + b.dz*S.len;
      this.send({ t: 'bf', id: b.id });
      for (const p of this.players.values()) {
        if (!live(p) || p.id === b.o) continue;
        let md = 1e9; for (const cy of [1, 2.4, 3.6]) md = Math.min(md, segDist(b.x, b.y, b.z, ex, ey, ez, p.x, p.y + cy, p.z));
        if (md <= S.w + .8) this.dmg(p, S.dmg, b.o, S.n);
      }
    }
    // zones (thunder / meteor)
    for (let i = this.zn.length - 1; i >= 0; i--) {
      const z = this.zn[i]; z.t -= dt; if (z.t > 0) continue;
      this.zn.splice(i, 1);
      const S = SP[z.s];
      const near = (z.s === 9 || z.s === 4) ? OBS.filter(o => Math.hypot(o[0]-z.x, o[1]-z.z) < S.rad*1.6 + o[2]).slice(0, 8).map(o => [o[0], o[1], +o[2].toFixed(2), +o[3].toFixed(2), o[4]]) : undefined;
      this.send({ t: 'zf', id: z.id, s: z.s, x: z.x, z: z.z, ob: near });
      for (const p of this.players.values()) {
        if (!live(p) || p.id === z.o) continue;
        const d = Math.hypot(p.x - z.x, p.z - z.z);
        if (d > S.rad + .8 || p.y > H(z.x, z.z) + 10) continue;
        this.dmg(p, z.s === 9 ? S.dmg * (1 - .6 * d / (S.rad + .8)) : S.dmg, z.o, S.n);
        if (S.kb && !p.dead) this.kb(p, p.x - z.x, p.z - z.z, S.kb, 11);
      }
    }
    // traps
    const TS = SP[3];
    for (let i = this.tr.length - 1; i >= 0; i--) {
      const t = this.tr[i]; t.life -= dt;
      if (t.life <= 0) { this.tr.splice(i, 1); this.send({ t: 'tx', id: t.id }); continue; }
      if (t.arm > 0) { t.arm -= dt; continue; }
      for (const p of this.players.values()) {
        if (!live(p) || p.id === t.o || p.inv > 0) continue;
        if (Math.hypot(p.x - t.x, p.z - t.z) < TS.rad && Math.abs(p.y - t.y) < 3.5) {
          this.tr.splice(i, 1); this.send({ t: 'tx', id: t.id, g: 1, x: t.x, z: t.z });
          p.root = TS.root; this.dmg(p, TS.dmg, t.o, TS.n);
          break;
        }
      }
    }
    // potions
    for (let i = 0; i < this.pots.length; i++) {
      const q = this.pots[i];
      if (!q.on) { q.t -= dt; if (q.t <= 0) { q.on = 1; this.send({ t: 'pr', i }); } continue; }
      for (const p of this.players.values()) {
        if (!live(p) || p.bag[q.k] >= 5) continue;
        if (Math.hypot(p.x - q.x, p.z - q.z) < 4.5 && Math.abs(p.y - H(q.x, q.z)) < 7) {
          p.bag[q.k]++; q.on = 0; q.t = 18;
          this.send({ t: 'pg', i, k: q.k, o: p.id });
          break;
        }
      }
    }
  }
  broadcastM() {
    const on = [...this.players.values()].filter(p => p.joined && isOn(p));
    const vis = on.filter(p => !p.dead).map(p => ({ id: p.id, n: p.n, c: p.c, x: p.x, y: p.y, z: p.z, r: p.r, m: p.m, hp: Math.round(p.hp), sh: (p.sh > 0 || p.inv > 0) ? 1 : 0, tg: p.tg, sp: p.sp }));
    if (this.t - this.sbT > 1) { this.sbT = this.t; this.sb = on.map(p => [p.n, p.k, p.d]).sort((a, b) => b[1] - a[1] || a[2] - b[2]).slice(0, 5); }
    const tn = this.tn.map(t => [t.id, +t.x.toFixed(2), +t.z.toFixed(2)]);
    const W = { ph: 'mg', rd: 1, pt: 0, fu: 0, fs: 'on', fl: 0, on: on.length, al: vis.length, sb: this.sb };
    for (const p of on) {
      const me = { hp: +p.hp.toFixed(1), mn: +p.mana.toFixed(1), sh: Math.round(p.sh), sl: +Math.max(0, p.slow).toFixed(1), rt: +Math.max(0, p.root).toFixed(1), bn: +Math.max(0, p.burn).toFixed(1), bl: p.bag.l, bm: p.bag.m, k: p.k, d: p.d, st: p.streak, dead: p.dead ? 1 : 0 };
      const wm = { t: 'w', p: vis.filter(q => q.id !== p.id), w: W, m: [], me };
      if (tn.length) wm.tn = tn;
      p.ws.send(JSON.stringify(wm));
    }
  }

  // ---------- messages ----------
  onMsg(p, m) {
    const magic = this.mode === 'magic';
    if (m.t === 'j') {
      p.n = String(m.n || 'Player').replace(/[<>]/g, '').slice(0, 16) || 'Player';
      p.c = Math.max(0, Math.min(3, m.c | 0));
      if (!p.joined) { p.joined = true; this.ev('➕ ' + p.n + ' joined'); }
    } else if (m.t === 's') {
      if (p.dead) return;
      p.x = num(m.x, 250); p.y = num(m.y, 100); p.z = num(m.z, 250); p.r = num(m.r, 20); p.m = m.m ? 1 : 0; p.c = Math.max(0, Math.min(3, m.c | 0));
      if (magic) { p.tg = this.players.has(m.tg | 0) && (m.tg | 0) !== p.id ? m.tg | 0 : 0; p.sp = Math.max(0, Math.min(SP.length - 1, m.sp | 0)); }
    } else if (m.t === 'chat') {
      const now = Date.now();
      if (!p.joined || now - (p.lc || 0) < 800) return;
      p.lc = now;
      const x = String(m.x || '').replace(/[<>]/g, '').trim().slice(0, 120);
      if (x) this.send({ t: 'chat', n: p.n, x, d: p.dead ? 1 : 0 });
    } else if (magic) {
      if (m.t === 'cast') this.cast(p, m);
      else if (m.t === 'drink' && !p.dead) {
        const k = m.k === 'm' ? 'm' : 'l';
        if (p.bag[k] > 0 && (k === 'l' ? p.hp < 100 : p.mana < 100)) {
          p.bag[k]--;
          if (k === 'l') p.hp = Math.min(100, p.hp + 45); else p.mana = Math.min(100, p.mana + 60);
          this.send({ t: 'drk', o: p.id, k });
        }
      }
    } else if (m.t === 'hit') {
      const mo = this.mons.find(q => q.id === m.id);
      if (mo) { const dx = p.x-mo.x, dz = p.z-mo.z, d = Math.hypot(dx, dz) || 1; if (d < 8) { mo.x -= dx/d*5; mo.z -= dz/d*5; } }
    } else if (m.t === 'die') {
      if (!p.dead && this.phase === 'night') { p.dead = true; this.ev('💀 ' + p.n + ' was killed by ' + String(m.by || 'a monster').replace(/[<>]/g, '').slice(0, 24)); }
    } else if (m.t === 'get') {
      const k = m.k, i = m.i | 0;
      if (this.items[k] && i >= 0 && i < this.items[k].length && !this.taken[k].has(i)) {
        const it = this.items[k][i];
        if (Math.hypot(p.x - it[0], p.z - it[1]) > 10) return;   // too far away to have picked it up
        this.taken[k].add(i); this.send({ t: 'g', k, i }, p);
      }
    } else if (m.t === 'wood') {
      if (Math.hypot(p.x-ZC[0], p.z-ZC[1]) < 7 && this.phase === 'night') {
        if (this.fs === 'out') this.relight(); else if (this.fuel < 100) this.fuel = Math.min(100, this.fuel + 30);
      }
    }
  }
}

// ===== rooms / connections =====
const rooms = new Map();
function assign(mode) {
  for (const r of [...rooms.values()].sort((a, b) => a.id - b.id)) if (r.mode === mode && r.players.size < MAX) return r;
  let id = 1; while (rooms.has(id)) id++;
  const r = new Room(id, mode); rooms.set(id, r); console.log('Created', mode, 'world', id); return r;
}
function findBySid(sid) {
  for (const r of rooms.values()) for (const p of r.players.values()) if (p.sid === sid) return { r, p };
  return null;
}
function removePlayer(room, p) {
  clearTimeout(p.leaveT);
  if (room.players.get(p.id) !== p) return;
  room.players.delete(p.id);
  if (p.joined) room.ev('➖ ' + p.n + ' left');
  if (room.players.size === 0) { rooms.delete(room.id); console.log('Closed empty world', room.id); }
}
function newPlayer(id, sid, ws, mode) {
  return { id, sid, ws, n: 'Player', c: 0, x: 0, y: 1.5, z: 0, r: 0, m: 0, dead: false, joined: false, tg: 0, sp: 0,
    hp: 100, mana: 100, sh: 0, shT: 0, slow: 0, root: 0, burn: 0, inv: 0, tw: 0, twI: 0, bhA: 0, bag: { l: 1, m: 1 }, cd: (() => { const c = []; c[11] = Date.now() + SP[11].lock*1000; return c; })(), k: 0, d: 0, streak: 0, respT: 0 };
}

const server = http.createServer((q, r) => {
  const modes = { surv: 0, magic: 0 }; let pl = 0;
  for (const x of rooms.values()) { modes[x.mode]++; pl += x.players.size; }
  r.writeHead(200, { 'content-type': 'text/plain' });
  r.end('Blockland server running. Worlds: ' + rooms.size + ' (survival ' + modes.surv + ', magic ' + modes.magic + ') players: ' + pl);
});
const wss = new WebSocketServer({ server, maxPayload: 2048 });
let pid = 1;
wss.on('connection', (ws, req) => {
  let q; try { q = new URL(req.url, 'http://x').searchParams; } catch { q = new URLSearchParams(); }
  const sid = /^[\w-]{8,40}$/.test(q.get('sid') || '') ? q.get('sid') : null;
  const mode = q.get('mode') === 'magic' ? 'magic' : 'surv';
  ws.isAlive = true; ws.tok = 80; ws.lt = Date.now();
  ws.on('pong', () => { ws.isAlive = true; });

  let room, p, resumed = false;
  const ex = sid && findBySid(sid);
  if (ex && ex.r.mode === mode) {                       // returning player: take over the old one
    room = ex.r; p = ex.p; resumed = true;
    clearTimeout(p.leaveT);
    const old = p.ws; p.ws = ws;
    if (old && old !== ws) { old.replaced = true; try { old.terminate(); } catch {} }
  } else {
    if (ex) removePlayer(ex.r, ex.p);                    // switched mode: drop the old one
    room = assign(mode);
    p = newPlayer(pid++, sid, ws, mode);
    if (mode === 'magic') { const [x, z] = room.spawnPt(); p.x = x; p.z = z; p.y = H(x, z) + .1; p.inv = 2.5; }
    room.players.set(p.id, p);
  }
  const hi = { t: 'hi', id: p.id, room: room.id, max: MAX, mode, resumed };
  if (mode === 'magic') {
    Object.assign(hi, { tod: (Date.now() - room.born) / 1000, deco: DECO.spec, sp: SP.map(s => [s.cost, s.cd]), bu: p.bu ? 1 : 0, cdl: [10, 11].map(i => +Math.max(0, ((p.cd[i] || 0) - Date.now()) / 1000).toFixed(1)), pots: room.pots.map(q => [q.x, q.z, q.k, q.on]), sx: p.x, sz: p.z, dead: p.dead ? 1 : 0 });
  } else {
    Object.assign(hi, { items: room.items, taken: { c: [...room.taken.c], a: [...room.taken.a], w: [...room.taken.w] }, dead: p.dead ? 1 : 0 });
  }
  ws.send(JSON.stringify(hi));

  ws.on('message', d => {
    if (p.ws !== ws) return;
    const now = Date.now();
    ws.tok = Math.min(80, ws.tok + (now - ws.lt) / 1000 * 60); ws.lt = now;
    if (ws.tok < 1) return; ws.tok--;
    ws.isAlive = true;
    let m; try { m = JSON.parse(d); } catch { return; }
    if (m && typeof m === 'object') { try { room.onMsg(p, m); } catch (e) { console.error('msg error', e); } }
  });
  ws.on('close', () => {
    if (p.ws !== ws) return;                              // already replaced by a newer connection
    p.ws = null; p.tg = 0;
    if (!p.joined) return removePlayer(room, p);
    p.leaveT = setTimeout(() => removePlayer(room, p), GRACE);
  });
  ws.on('error', () => {});
});

// heartbeat: drop half-open sockets quickly so a ghost never lingers
setInterval(() => {
  for (const ws of wss.clients) {
    if (!ws.isAlive) { ws.terminate(); continue; }
    ws.isAlive = false; try { ws.ping(); } catch {}
  }
}, 8000);

let tk = 0;
setInterval(() => {
  tk++;
  for (const r of rooms.values()) {
    try { r.tick(.05 * SPEED); if (tk % 2 === 0) r.broadcast(); } catch (e) { console.error('tick error', e); }
  }
}, 50);

server.listen(process.env.PORT || 3000, () => console.log('Blockland server on port', process.env.PORT || 3000));
