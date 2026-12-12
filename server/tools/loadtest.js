// Load test: node loadtest.js <host:port> <rift players> <survival players> <magic players> <seconds>
const WebSocket = require(require('path').resolve(__dirname, '../../legacy-node/node_modules/ws'));
const [, , host, nr, ns, nm, secs] = process.argv; let open = 0, got = 0, bytes = 0;
const mk = (q, onmsg, tick) => { const ws = new WebSocket(`ws://${host}/?${q}`); let st = {};
  ws.on('open', () => { open++; tick(ws, st, 'open'); st.iv = setInterval(() => tick(ws, st, 'tick'), 100); });
  ws.on('message', d => { got++; bytes += d.length; onmsg && onmsg(JSON.parse(d), st); }); ws.on('error', () => {}); return ws; };
const sid = () => 'load' + Math.random().toString(36).slice(2, 12);
for (let i = 0; i < +nr; i++) setTimeout(() => mk('sid=' + sid(), (m, st) => { if (m.t === 's') st.me = m.me; }, (ws, st, ev) => {
  if (ev === 'open') return ws.send(JSON.stringify({ t: 'j', n: 'L' + i, c: i % 5 })); st.n = (st.n || 0) + 1;
  if (!process.env.NOMV && st.n % 3 === 0) ws.send(JSON.stringify({ t: 'mv', x: Math.random() * 200 - 100, z: Math.random() * 200 - 100 }));
  if (!process.env.NOSK && st.n % 9 === 0) ws.send(JSON.stringify({ t: 'sk', i: Math.floor(Math.random() * 9), x: Math.random() * 100 - 50, z: Math.random() * 100 - 50 })); }), i * 15);
for (const [n, mode] of [[+ns, 'surv'], [+nm, 'magic']]) for (let i = 0; i < n; i++) setTimeout(() => mk(`mode=${mode}&sid=${sid()}`, null, (ws, st, ev) => {
  if (ev === 'open') return ws.send(JSON.stringify({ t: 'j', n: 'P' + i, c: i % 4 })); st.a = (st.a || 0) + .2;
  ws.send(JSON.stringify({ t: 's', x: 30 + Math.cos(st.a) * 20, y: 5, z: Math.sin(st.a) * 20, r: st.a, m: 1, c: 1, tg: 0, sp: 0 }));
  if (mode === 'magic' && Math.random() < .05) ws.send(JSON.stringify({ t: 'cast', s: Math.floor(Math.random() * 10), dx: 1, dy: 0, dz: 0, ax: 40, az: 0 })); }), i * 8);
setTimeout(() => { console.log(`clients open: ${open}, msgs received: ${got}, MB received: ${(bytes / 1e6).toFixed(1)}`); process.exit(0); }, secs * 1000);
