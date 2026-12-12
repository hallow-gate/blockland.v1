// Drives a game server with a scripted set of clients and records the *shape* of every message
// (message type -> key structure). Run against the original Node servers and the Rust server, then diff.
//   node parity.js <ws-base-url> <scenario: surv|magic|rift> <out.json>
const WebSocket = require(require('path').resolve(__dirname, '../../legacy-node/node_modules/ws'));
const [, , base, scenario, outFile] = process.argv;
const shapes = {}, counts = {}, evKinds = {};
function shape(v, d = 0) {
  if (v === null) return 'null'; if (Array.isArray(v)) return d > 3 ? '[]' : '[' + (v.length ? [...new Set(v.slice(0, 12).map(x => shape(x, d + 1)))].sort().join('|') : '') + ']';
  if (typeof v === 'object') return '{' + Object.keys(v).sort().map(k => k + ':' + (d > 3 ? '_' : shape(v[k], d + 1))).join(',') + '}';
  return typeof v === 'number' ? 'n' : typeof v === 'string' ? 's' : typeof v;
}
function rec(m, who) {
  const t = m.t || '?'; counts[t] = (counts[t] || 0) + 1;
  // top level: record keys only (array element shapes vary with game state)
  const topKeys = Object.keys(m).sort().join(',');
  (shapes[t] = shapes[t] || new Set()).add(topKeys);
  if (t === 's') for (const e of m.ev || []) { const k = e.k; (evKinds[k] = evKinds[k] || new Set()).add(Object.keys(e).sort().join(',')); }
  if (m.t === 'ev' || ['px', 'pj', 'bm', 'cs', 'zn', 'zf', 'tn0', 'tnx', 'bh', 'tr', 'tx', 'fx', 'dm', 'hurt', 'g', 'chat', 'drk', 'pg', 'pr'].includes(m.t)) { const key = t + (m.k ? ':' + m.k : ''); (evKinds['msg:' + key] = evKinds['msg:' + key] || new Set()).add(shape(m)); }
  if (['hi', 'ro', 'defs'].includes(t)) (evKinds['full:' + t] = evKinds['full:' + t] || new Set()).add(shape(m, 1));
}
const sleep = ms => new Promise(r => setTimeout(r, ms));
function client(url, who) {
  const ws = new WebSocket(url); const c = { ws, who, msgs: [], me: null, id: null };
  ws.on('message', d => { const m = JSON.parse(d); rec(m, who); c.msgs.push(m); if (m.t === 'hi') c.id = m.id; if (m.t === 's') c.me = m.me; c.last = m; });
  ws.on('error', e => console.error(who, 'ws error', e.message));
  c.send = o => ws.readyState === 1 && ws.send(JSON.stringify(o));
  c.open = new Promise(r => ws.on('open', r)); return c;
}
async function runSurv() {
  const a = client(base + '/?mode=surv&sid=parityA0001', 'A'), b = client(base + '/?mode=surv&sid=parityB0001', 'B');
  await Promise.all([a.open, b.open]); a.send({ t: 'j', n: 'Alice', c: 1 }); b.send({ t: 'j', n: 'Bob<>', c: 2 });
  let x = 0;
  for (let i = 0; i < 90; i++) { a.send({ t: 's', x: x, y: 2, z: -7 + 3, r: 1, m: 1, c: 1 }); b.send({ t: 's', x: -x, y: 2, z: 20, r: 0, m: 0, c: 2 }); x = (x + .5) % 10;
    if (i === 10) { a.send({ t: 'chat', x: 'hello <b>' }); a.send({ t: 'hit', id: 1 }); a.send({ t: 'get', k: 'c', i: 0 }); a.send({ t: 'wood' }); }
    if (i === 60) b.send({ t: 'die', by: 'Shadow' });
    await sleep(100); }
  a.ws.close(); await sleep(300); const a2 = client(base + '/?mode=surv&sid=parityA0001', 'A2'); await a2.open; await sleep(700); a2.ws.close(); b.ws.close();
}
async function runMagic() {
  const a = client(base + '/?mode=magic&sid=parityA0001', 'A'), b = client(base + '/?mode=magic&sid=parityB0001', 'B');
  await Promise.all([a.open, b.open]); a.send({ t: 'j', n: 'Alice', c: 1 }); b.send({ t: 'j', n: 'Bob', c: 2 }); await sleep(400);
  const pos = c => ({ x: c.msgs.find(m => m.t === 'hi').sx, z: c.msgs.find(m => m.t === 'hi').sz });
  const pa = pos(a), pb = pos(b);
  for (let i = 0; i < 170; i++) {
    // stand the two players 12 units apart so every spell can reach
    a.send({ t: 's', x: 20, y: 6, z: 20, r: 0, m: 0, c: 1, tg: b.id, sp: i % 12 }); b.send({ t: 's', x: 20, y: 6, z: 32, r: 0, m: 0, c: 2, tg: a.id, sp: 0 });
    if (i % 8 === 0 && i < 100) { const s = Math.floor(i / 8) % 12; a.send({ t: 'cast', s, dx: 0, dy: 0, dz: 1, ax: 20, az: 32, sk: 1 }); }
    if (i === 105) { a.send({ t: 'drink', k: 'l' }); a.send({ t: 'drink', k: 'm' }); a.send({ t: 'chat', x: 'gg' }); }
    await sleep(100);
  }
  a.ws.close(); b.ws.close();
}
async function runRift() {
  const url = base + '/?sid=';
  const a = client(url + 'parityA0001', 'A'), b = client(url + 'parityB0001', 'B'); await Promise.all([a.open, b.open]);
  a.send({ t: 'pg', c: 5 }); a.send({ t: 'j', n: 'Alice', c: 0 }); b.send({ t: 'j', n: 'Bob', c: 1 }); await sleep(800);
  const heroA = a.msgs.find(m => m.t === 'hi'); let n = 0;
  for (let i = 0; i < 300; i++) {
    const me = a.me || {}; const mx = me.x || 0, mz = me.z || 0;
    if (i === 5) { a.send({ t: 'buy', it: 0 }); a.send({ t: 'buy', it: 17 }); a.send({ t: 'buy', it: 1 }); a.send({ t: 'sell', s: 0 }); a.send({ t: 'buy', it: 1 }); }
    if (i === 8) a.send({ t: 'rc' });
    if (i % 3 === 0) a.send({ t: 'mv', x: i % 60 < 30 ? -60 : -20, z: i % 60 < 30 ? 60 : 20 });
    if (i % 20 === 5) a.send({ t: 'dir', x: 1, z: 0 });
    if (i > 10 && i % 5 === 0) a.send({ t: 'sk', i: n++ % 12, x: mx - 20, z: mz + 20, id: 0, sk: 1 });
    if (i % 7 === 0) a.send({ t: 'atk', id: 0 });
    if (i % 11 === 0) b.send({ t: 'sk', i: (i / 11 | 0) % 12, x: 0, z: 0 });
    await sleep(100);
  }
  a.ws.close(); await sleep(200); const a2 = client(url + 'parityA0001', 'A2'); await a2.open; await sleep(600); a2.ws.close(); b.ws.close();
}
(async () => {
  await ({ surv: runSurv, magic: runMagic, rift: runRift })[scenario]();
  await sleep(300);
  const out = { counts, shapes: Object.fromEntries(Object.entries(shapes).map(([k, v]) => [k, [...v].sort()])), ev: Object.fromEntries(Object.entries(evKinds).map(([k, v]) => [k, [...v].sort()])) };
  require('fs').writeFileSync(outFile, JSON.stringify(out, null, 1)); console.log(scenario, 'done:', Object.keys(counts).length, 'message types,', Object.keys(evKinds).length, 'event shapes');
  process.exit(0);
})();
