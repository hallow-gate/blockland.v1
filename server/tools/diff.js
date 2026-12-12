// node diff.js legacy.json rust.json  -> shows message types / key sets that differ
const [, , A, B] = process.argv; const a = require(require('path').resolve(A)), b = require(require('path').resolve(B));
let bad = 0;
const cmp = (name, x, y) => { const sx = new Set(Object.keys(x)), sy = new Set(Object.keys(y));
  for (const k of sx) if (!sy.has(k)) { console.log(`[${name}] only in legacy: ${k} (x${(a.counts[k] || '')})`); bad++; }
  for (const k of sy) if (!sx.has(k)) { console.log(`[${name}] only in rust:   ${k}`); bad++; }
  for (const k of sx) if (sy.has(k)) { const p = JSON.stringify(x[k]), q = JSON.stringify(y[k]); if (p !== q) {
    const ex = new Set(x[k]), ey = new Set(y[k]); const lo = [...ex].filter(v => !ey.has(v)), ro = [...ey].filter(v => !ex.has(v));
    if (lo.length || ro.length) { console.log(`[${name}] ${k} differs`); lo.slice(0, 2).forEach(v => console.log('   legacy:', v.slice(0, 260))); ro.slice(0, 2).forEach(v => console.log('   rust:  ', v.slice(0, 260))); bad++; } } } };
cmp('msg types', a.shapes, b.shapes); cmp('events', a.ev, b.ev);
console.log(bad ? `\n${bad} difference(s)` : '\nIDENTICAL message structure');
