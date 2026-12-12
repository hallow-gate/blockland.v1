// Idle human + 9 bots for N real seconds (servers started with SPEED=20): prints the match trajectory.
const WebSocket = require(require('path').resolve(__dirname, '../../legacy-node/node_modules/ws'));
const [, , url, secs] = process.argv; const ws = new WebSocket(url + '/?sid=longrun0001');
let rows = null, lastT = -1, bd = {}, nextPrint = 0, last = null; const out = [];
ws.on('open', () => setTimeout(() => ws.send(JSON.stringify({ t: 'j', n: 'Idle', c: 0 })), 300));
ws.on('message', d => { const m = JSON.parse(d);
  if (m.t === 'hi') for (const b of m.blds) bd[b[0]] = { k: b[1], hp: b[7], alive: 1 };
  if (m.t === 'ro') rows = m.rows;
  if (m.t === 's') { last = m; if (m.bd) for (const b of m.bd) if (bd[b[0]]) { bd[b[0]].hp = b[1]; bd[b[0]].alive = b[2]; }
    if (m.T >= nextPrint && m.ph !== 'lobby') { nextPrint += 100; const r = rows || [];
      const dead = Object.values(bd).filter(b => !b.alive); out.push({ T: Math.round(m.T), minions: m.m.length, jungle: m.j.length, kills: m.kl.join('/'), lvl: r.reduce((a, x) => a + x[4], 0), cs: r.reduce((a, x) => a + x[8], 0), towersDown: dead.filter(b => b.k === 't').length, inhibDown: dead.filter(b => b.k === 'i').length, ph: m.ph, gold: r.reduce((a, x) => a + x[10], 0) }); } } });
setTimeout(() => { console.table(out); process.exit(0); }, secs * 1000);
