// Dev tool: pulls the balance/map data out of the ORIGINAL Node servers (server.js, rift-server.js)
// into server/data/*.json (embedded in the Rust binary) and writes reference outputs used by the Rust tests.
// Usage (from repo root, original files in ./legacy-node/):  node server/tools/extract-data.js
const fs = require('fs'), vm = require('vm'), path = require('path');
const root = path.resolve(__dirname, '..', '..');
const legacy = fs.existsSync(path.join(root, 'legacy-node')) ? path.join(root, 'legacy-node') : root;
const stub = { require: m => ({ createServer: () => ({ listen() {}, on() {} }), WebSocketServer: function () { return { on() {}, clients: [] }; } }), process: { env: {} }, console, setInterval() {}, Math, Date };
function run(file, cutAt, exportExpr) {
  let src = fs.readFileSync(path.join(legacy, file), 'utf8'); const i = src.indexOf(cutAt); if (i < 0) throw new Error('cut marker not found in ' + file);
  const ctx = vm.createContext(Object.assign({}, stub)); vm.runInContext(src.slice(0, i) + '\n;globalThis.__X=' + exportExpr + ';', ctx, { filename: file }); return ctx.__X;
}
const out = path.join(root, 'server', 'data'), fx = path.join(root, 'server', 'tests', 'fixtures');
const R = run('rift-server.js', 'class Game {', `({CH:CH.map(({sk,...c})=>c),SPELLS,ITEMS,BOT_BUILD,LANE_W,LANES,NEX,FOUNT,FR,BLD_BLUE,CAMP_BASE,CAMP_MIR,MON,CAMP_COMP,CAMP_RESP,CAMP_FIRST,DV,BUSH_HALF,
  expect:{ROCKS,BUSHES,CAMPS,grid:Array.from(grid),MAP_MSG,DEFS_MSG:JSON.parse(DEFS_MSG)}})`);
const expect = R.expect; delete R.expect;
fs.writeFileSync(path.join(out, 'rift.json'), JSON.stringify(R));
fs.writeFileSync(path.join(fx, 'rift_map_expected.json'), JSON.stringify(expect));
const B = run('server.js', 'class Room {', `({SP,ZC,ZR,expect:{SURV_OBS}})`);
const bexp = B.expect; delete B.expect;
fs.writeFileSync(path.join(out, 'blockland.json'), JSON.stringify(B));
fs.writeFileSync(path.join(fx, 'surv_obs_expected.json'), JSON.stringify(bexp));
console.log('rift.json', fs.statSync(path.join(out, 'rift.json')).size, 'bytes; blockland.json', fs.statSync(path.join(out, 'blockland.json')).size, 'bytes');
console.log('rocks', expect.ROCKS.length, 'bushes', expect.BUSHES.length, 'camps', expect.CAMPS.length, 'surv obstacles', bexp.SURV_OBS.length);
