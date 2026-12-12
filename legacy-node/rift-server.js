// Rift Arena — 5v5 MOBA server (Node.js + ws). Runs as its own service (own port / own Render web service).
//   node rift-server.js        (PORT env var respected, SPEED env var only for testing)
// Server-authoritative: movement, pathfinding, minions, turrets, jungle, spells, gold, items, fog of war.
'use strict';
const http = require('http');
const { WebSocketServer } = require('ws');

const SPEED = +process.env.SPEED || 1, DT = .05, MAXH = 10, GRACE = 45000, PRE = +process.env.PRE_S || 25;
const hyp = Math.hypot, rnd = (a, b) => a + Math.random() * (b - a), clamp = (v, a, b) => v < a ? a : v > b ? b : v;
const r1 = v => Math.round(v * 10) / 10, r1x = r1;

// ============================================================ champions
// ability kinds: line (skillshot), circle (ground AoE, delayed), self (AoE around caster), dash, shield, heal, buff, target
const CH = [
  { n: 'Pyra', role: 'Pyromancer', col: 0xff5a1a, rng: 11, ms: 6.7, hp: [520, 82], mp: [300, 42], ad: [50, 3], ar: [22, 3.4], mr: [30, 1.2], ai: 1.0, ps: 30, sk: [
    { n: 'Fireball', ic: '🔥', k: 'line', cd: 5, mp: 50, rng: 24, w: 1.5, spd: 34, dmg: [65, 22], ap: .65, ty: 'm', col: 0xff6a1a, d: 'Hurl a fireball that burns the first enemy hit.' },
    { n: 'Flame Pillar', ic: '🌋', k: 'circle', cd: 9, mp: 70, rng: 22, r: 5, delay: .7, dmg: [70, 28], ap: .6, ty: 'm', slow: [25, 1.5], col: 0xff3a1a, d: 'A pillar of flame erupts, damaging and slowing.' },
    { n: 'Blink', ic: '✨', k: 'dash', cd: 11, mp: 60, dist: 12, spd: 70, dmg: [0, 0], col: 0xffd24a, d: 'Teleport a short distance.' },
    { n: 'Meteor Fall', ic: '☄️', k: 'circle', cd: 65, mp: 100, rng: 45, r: 9, delay: 1.3, dmg: [200, 60], ap: .9, ty: 'm', stun: .5, col: 0xff8a2a, d: 'Call a giant meteor. Huge damage in a big area.' }] },
  { n: 'Glacia', role: 'Cryomancer', col: 0x6ad8ff, rng: 11, ms: 6.6, hp: [510, 80], mp: [320, 44], ad: [49, 3], ar: [21, 3.3], mr: [30, 1.2], ai: 1.0, ps: 30, sk: [
    { n: 'Ice Shard', ic: '🧊', k: 'line', cd: 6, mp: 50, rng: 24, w: 1.5, spd: 30, dmg: [55, 20], ap: .6, ty: 'm', slow: [45, 1.6], col: 0x8be4ff, d: 'Shoot a shard that slows the first enemy hit.' },
    { n: 'Frost Nova', ic: '❄️', k: 'self', cd: 11, mp: 70, r: 7, dmg: [60, 22], ap: .5, ty: 'm', slow: [35, 2], col: 0xbdf0ff, d: 'Burst of frost around you slows enemies.' },
    { n: 'Ice Barrier', ic: '🛡️', k: 'shield', cd: 14, mp: 60, sh: [90, 30], ap: .5, dur: 3, col: 0x8be4ff, d: 'Encase yourself in ice that absorbs damage.' },
    { n: 'Blizzard', ic: '🌨️', k: 'circle', cd: 70, mp: 100, rng: 40, r: 12, delay: .9, dmg: [170, 55], ap: .8, ty: 'm', stun: 1.1, slow: [50, 2], col: 0xaee8ff, d: 'A storm freezes and stuns everything inside.' }] },
  { n: 'Volt', role: 'Stormblade', col: 0xffe14a, rng: 4, ms: 7.1, hp: [560, 90], mp: [280, 38], ad: [56, 3.6], ar: [26, 3.6], mr: [32, 1.3], ai: .85, ps: 0, sk: [
    { n: 'Lightning Rush', ic: '⚡', k: 'dash', cd: 8, mp: 45, dist: 11, spd: 55, w: 2.5, dmg: [50, 20], ap: .5, ty: 'm', col: 0xffe14a, d: 'Dash forward, shocking enemies you pass.' },
    { n: 'Static Field', ic: '🌩️', k: 'self', cd: 9, mp: 55, r: 6, dmg: [45, 18], ap: .45, ty: 'm', slow: [30, 1.5], col: 0xfff08a, d: 'Electrify the air around you.' },
    { n: 'Overcharge', ic: '💨', k: 'buff', cd: 13, mp: 50, ms: [35, 3], col: 0xfff08a, d: 'Surge with speed.' },
    { n: 'Thunder Strike', ic: '🌩', k: 'target', cd: 60, mp: 100, rng: 20, dmg: [180, 65], ap: .9, ty: 'm', stun: .7, col: 0xffffff, d: 'Call lightning down on an enemy champion.' }] },
  { n: 'Terra', role: 'Earthshaker', col: 0x9a7a4a, rng: 4, ms: 6.5, hp: [620, 105], mp: [260, 34], ad: [54, 3.4], ar: [32, 4.2], mr: [34, 1.6], ai: .95, ps: 0, sk: [
    { n: 'Rock Throw', ic: '🪨', k: 'line', cd: 8, mp: 55, rng: 16, w: 2.2, spd: 24, dmg: [60, 20], ap: .5, ty: 'm', stun: .8, col: 0xb89a6a, d: 'Hurl a boulder that stuns.' },
    { n: 'Stone Skin', ic: '🗿', k: 'shield', cd: 14, mp: 60, sh: [120, 40], ap: .4, dur: 3.5, col: 0xb89a6a, d: 'Harden your skin to absorb damage.' },
    { n: 'Charge', ic: '🐗', k: 'dash', cd: 10, mp: 50, dist: 10, spd: 45, w: 3, dmg: [40, 16], ap: .4, ty: 'm', slow: [40, 1.2], col: 0xd2b27a, d: 'Rush forward, slowing enemies hit.' },
    { n: 'Earthquake', ic: '🌍', k: 'self', cd: 75, mp: 100, r: 11, dmg: [140, 45], ap: .7, ty: 'm', stun: 1.3, col: 0xd2b27a, d: 'Shatter the ground, stunning nearby enemies.' }] },
  { n: 'Lumi', role: 'Lightweaver', col: 0xfff2b0, rng: 10, ms: 6.6, hp: [500, 78], mp: [340, 48], ad: [48, 2.8], ar: [20, 3], mr: [30, 1.2], ai: 1.0, ps: 28, sk: [
    { n: 'Light Orb', ic: '🔆', k: 'line', cd: 5, mp: 45, rng: 24, w: 1.6, spd: 32, dmg: [50, 18], ap: .6, ty: 'm', col: 0xfff2b0, d: 'Fire an orb of pure light.' },
    { n: 'Blessing', ic: '💚', k: 'heal', cd: 12, mp: 70, r: 9, heal: [70, 25], ap: .5, col: 0x9affb0, d: 'Heal yourself and nearby allies.' },
    { n: 'Haste', ic: '🍃', k: 'buff', cd: 14, mp: 55, r: 8, ms: [30, 3], col: 0x9affd0, d: 'Grant nearby allies speed.' },
    { n: 'Radiance', ic: '🌟', k: 'self', cd: 70, mp: 110, r: 14, heal: [150, 50], hap: .6, dmg: [110, 40], ap: .5, ty: 'm', col: 0xffffff, d: 'Heal allies and sear enemies around you.' }] },
];

// ---- shared spell book (every champion uses the same 12 spells; switch pages to reach them) ----
const SPELLS = [
  { n: 'Fireball', ic: '🔥', k: 'line', cd: 4, mp: 40, rng: 26, w: 1.5, spd: 34, dmg: [60, 14], ap: .6, ty: 'm', splash: 3.4, col: 0xff6a1a, d: 'Fiery orb that explodes on impact, hurting nearby foes.', lv: 1 },
  { n: 'Prism Beam', ic: '🌈', k: 'line', chg: .8, beam: 1, cd: 9, mp: 70, rng: 34, w: 1.7, spd: 150, pierce: 1, endBurst: 4.5, dmg: [90, 20], ap: .8, ty: 'm', col: 0xff7af0, d: 'Piercing beam. Hits everything in a line.', lv: 1 },
  { n: 'Water Orb', ic: '💧', k: 'line', cd: 3, mp: 28, rng: 24, w: 1.4, spd: 30, dmg: [35, 8], ap: .4, ty: 'm', slow: [40, 2], splash: 3.2, splashSlow: 1, col: 0x4aa8ff, d: 'Soaking orb. Slows its target.', lv: 1 },
  { n: 'Arcane Trap', ic: '🪤', k: 'trap', cd: 10, mp: 50, rng: 24, r: 3.4, arm: 1, life: 30, dmg: [45, 10], ap: .4, ty: 'm', root: 2, col: 0xc070ff, d: 'Hidden rune. Roots the first foe who steps on it.', lv: 1 },
  { n: 'Thunder', ic: '⚡', k: 'circle', cd: 8, mp: 60, rng: 30, r: 4.5, delay: 1, echo: .45, dmg: [85, 18], ap: .7, ty: 'm', stun: .4, col: 0xfff060, d: 'Lightning strikes a chosen spot after a short delay.', lv: 1 },
  { n: 'Frost Shards', ic: '❄️', k: 'line', cd: 6, mp: 46, rng: 22, w: .9, spd: 42, cnt: 3, spread: .13, splash: 2.2, dmg: [26, 6], ap: .3, ty: 'm', slow: [25, 1.5], col: 0xbdf0ff, d: 'A fan of three icy shards.', lv: 1 },
  { n: 'Wind Blink', ic: '🌀', k: 'flash', cd: 12, mp: 40, dist: 14, land: { r: 5.5, dmg: [24, 5], ap: .25, kb: 5, slow: [25, 1.2] }, col: 0x9affd0, d: 'Blink forward. Stops at walls.', lv: 1 },
  { n: 'Aegis', ic: '🛡️', k: 'shield', cd: 14, mp: 55, sh: [100, 20], ap: .6, dur: 4, share: 7, col: 0x8be4ff, d: 'Barrier that absorbs damage.', lv: 1 },
  { n: 'Gust', ic: '💨', k: 'line', cd: 7, mp: 36, rng: 20, w: 1.8, spd: 38, dmg: [18, 4], ap: .2, ty: 'm', kb: 9, splash: 3.2, splashKb: 1, col: 0xd8f8ff, d: 'Blast of wind that shoves foes back.', lv: 1 },
  { n: 'Meteor', ic: '☄️', k: 'circle', cd: 40, mp: 110, rng: 40, r: 8, delay: 1.6, echo: .4, dmg: [190, 35], ap: .9, ty: 'm', kb: 7, stun: .5, col: 0xff8a2a, d: 'Huge impact. Damages and knocks back. Unlocks at level 3.', lv: 3 },
  { n: 'Tornado', ic: '🌪️', k: 'line', torn: 1, aoe: 4.5, cd: 14, mp: 70, rng: 22, w: 1.7, spd: 12, dmg: [40, 8], ap: .4, ty: 'm', col: 0xcfe8ef, d: 'Rolls through walls, towers and minions (damaging minions). Stops on the first enemy champion: lifts, stuns and twirls it for 2s (no damage). Unlocks at level 2.', lv: 2 },
  { n: 'Black Hole', ic: '🕳️', k: 'bh', cd: 120, mp: 150, rng: 36, r: 11, core: 2.8, life: 5, dEdge: [26, 2.2], dCore: [46, 3.4], ap: .35, pctE: .012, pctC: .028, col: 0x9a5aff, d: 'Flat gravity well. Drags foes in: Nothing escapes except by dashing or blinking out. Heavy damage, worst in the core (plus a % of max HP). Unlocks at level 6.', lv: 6 },
];
for (const c of CH) c.sk = SPELLS;
const FXK = ['burn', 'chill', 'vamp', 'lvamp', 'thorns', 'ward', 'surge', 'exec', 'combo', 'mref'];
const ITEMS = [   // [name, icon, cost, stats, category, description]
  ['Vital Draught', '🧪', 50, {}, 'use', 'Drink: heal 120 over 6s.'],
  ['Spark Tome', '📘', 435, { ap: 20 }, 'magic', ''],
  ['Cinder Wand', '🪄', 850, { ap: 45 }, 'magic', ''],
  ['Mystic Spire', '🔮', 1250, { ap: 70 }, 'magic', ''],
  ["Scholar's Codex", '📖', 1300, { ap: 40, mp: 300, cdr: .1 }, 'magic', ''],
  ['Hollow Scepter', '🕳️', 2600, { ap: 80, mpen: .35 }, 'magic', 'Spells ignore 35% of magic resist.'],
  ['Crown of Echoes', '👑', 3000, { ap: 130, apPct: .25 }, 'magic', 'Total ability power +25%.'],
  ['Heartstone', '💎', 400, { hp: 150 }, 'health', ''],
  ['Titan Girdle', '🟥', 1000, { hp: 350 }, 'health', ''],
  ['Verdant Core', '💗', 2600, { hp: 800, hpr: 8 }, 'health', 'Strong health regeneration.'],
  ['Bark Vest', '🧥', 300, { ar: 15 }, 'defense', ''],
  ['Ironweave', '⛓️', 800, { ar: 40 }, 'defense', ''],
  ['Spirit Cloth', '🧣', 450, { mr: 25 }, 'defense', ''],
  ['Mist Cloak', '🌀', 900, { mr: 50 }, 'defense', ''],
  ['Briar Plate', '🦔', 2700, { ar: 80, hp: 350, thorns: .25 }, 'defense', 'THORNS: reflects 25% of basic-attack damage as magic damage.'],
  ['Wraith Shroud', '👻', 2900, { hp: 450, mr: 60, hpr: 5 }, 'defense', ''],
  ['Azure Gem', '💠', 350, { mp: 250 }, 'magic', ''],
  ['Wayfarer Boots', '👢', 300, { ms: .7 }, 'boots', ''],
  ['Gale Treads', '🥾', 1100, { ms: 1.1, ap: 12 }, 'boots', 'Slightly faster.'],
  ['Veil Talisman', '🧿', 2600, { ap: 40, hp: 250, mr: 50, ward: 1 }, 'defense', 'WARD: below 30% HP, gain a shield (45s cooldown).'],
  ['Chrono Sphere', '⏳', 2900, { ap: 80, ar: 45, cdr: .15 }, 'defense', ''],
  ['Emberheart', '🔥', 2200, { ap: 60, burn: 10 }, 'effect', 'IGNITE: spells set foes aflame, burning for 3s.'],
  ['Rimefang', '🧊', 2200, { ap: 55, hp: 200, chill: 1 }, 'effect', 'CHILL: every spell hit slows the foe 20%.'],
  ['Lifebloom Idol', '🌿', 2100, { ap: 60, vamp: .15 }, 'effect', 'BLOOM: heal for 15% of spell damage dealt.'],
  ["Stormcaller's Crown", '🌩️', 2300, { ap: 70, surge: 1, cdr: .1 }, 'effect', 'SURGE: casting a spell grants a burst of speed.'],
  ["Duelist's Mark", '🎯', 2200, { ap: 65, exec: .25 }, 'effect', 'EXECUTE: +25% spell damage to foes under 35% HP.'],
  ['Mindbreaker Lens', '🔭', 2200, { ap: 60, combo: .2 }, 'effect', 'COMBO: +20% spell damage vs. slowed, stunned or rooted foes.'],
  ['Siphon Bead', '🔋', 1100, { ap: 25, mp: 400, mref: .2 }, 'effect', 'Refunds 20% of mana spent on spells.'],
  ['Reaver Fang', '🦷', 900, { ad: 40, lvamp: .12 }, 'effect', 'Basic attacks heal for 12% of damage.'],
];
const BOT_BUILD = [17, 2, 21, 4, 6, 19];


// ============================================================ map
const LANE_W = 16;
const LANES = {
  mid: [[-108, 108], [-72, 72], [-36, 36], [0, 0], [36, -36], [72, -72], [108, -108]],
  top: [[-125, 96], [-125, 50], [-125, -20], [-125, -80], [-112, -112], [-80, -125], [-20, -125], [50, -125], [96, -125]],
  bot: [[-96, 125], [-50, 125], [20, 125], [80, 125], [112, 112], [125, 80], [125, 20], [125, -50], [125, -96]],
};
const LNAMES = ['top', 'mid', 'bot'];
const NEX = [[-120, 120], [120, -120]], FOUNT = [[-134, 134], [134, -134]], FR = 14;
const neg = p => [-p[0], -p[1]], ref2 = p => [-p[1], -p[0]];
const BLD_BLUE = [   // [kind, lane, tier, x, z]  tier 0 = outer … 2 = inhibitor turret, 3 = inhibitor
  ['t', 'mid', 0, -30, 30], ['t', 'mid', 1, -58, 58], ['t', 'mid', 2, -84, 84], ['i', 'mid', 3, -100, 100],
  ['t', 'top', 0, -125, -52], ['t', 'top', 1, -125, 10], ['t', 'top', 2, -125, 62], ['i', 'top', 3, -125, 92],
  ['t', 'bot', 0, 52, 125], ['t', 'bot', 1, -10, 125], ['t', 'bot', 2, -62, 125], ['i', 'bot', 3, -92, 125],
  ['t', 'nex', 0, -99, 117], ['t', 'nex', 1, -117, 99],
];
const CAMP_BASE = [['blue', -78, 18], ['gromp', -102, -8], ['wolves', -66, -22]];
const CAMP_MIR = { blue: 'red', gromp: 'krugs', wolves: 'raptors' };
const MON = {   // name: [hp, dmg, range, rate, radius, speed, gold, xp, buff]
  sentinel: [2000, 55, 3.5, 1.4, 1.6, 4.5, 70, 150, 'blue'], sentry: [600, 25, 3, 1.3, .9, 4.5, 15, 40],
  bramble: [2000, 60, 3.5, 1.4, 1.6, 4.5, 70, 150, 'red'], cinder: [600, 25, 3, 1.3, .9, 4.5, 15, 40],
  gromp: [1700, 60, 3.5, 1.5, 1.6, 4, 80, 110], wolfB: [1300, 45, 3, 1.2, 1.3, 5, 55, 80], wolf: [600, 20, 2.5, 1.1, .9, 5, 25, 40],
  raptorB: [1100, 40, 3, 1.1, 1.2, 5.5, 40, 70], raptor: [450, 16, 2.5, 1, .8, 5.5, 20, 30],
  krugB: [1800, 55, 3.5, 1.5, 1.7, 3.8, 60, 80], krug: [700, 22, 3, 1.3, 1.1, 3.8, 30, 45],
  dragon: [5000, 85, 8, 1.8, 3, 4, 100, 300, 'dragon'], drovalt: [9500, 125, 9, 2, 4, 4, 300, 600, 'drovalt'],
};
const CAMP_COMP = {
  blue: [['sentinel', 0, 0], ['sentry', 3, 2], ['sentry', -3, 2]], red: [['bramble', 0, 0], ['cinder', 3, 2], ['cinder', -3, 2]],
  gromp: [['gromp', 0, 0]], wolves: [['wolfB', 0, 0], ['wolf', 3, 2], ['wolf', -3, 2]],
  raptors: [['raptorB', 0, 0], ['raptor', 3, 2], ['raptor', -3, 2], ['raptor', 0, 4]], krugs: [['krugB', 0, 0], ['krug', 3, 2]],
  dragon: [['dragon', 0, 0]], drovalt: [['drovalt', 0, 0]],
};
const CAMP_RESP = { blue: 300, red: 300, gromp: 100, wolves: 100, raptors: 100, krugs: 100, dragon: 240, drovalt: 300 };
const CAMP_FIRST = { blue: 20, red: 20, gromp: 20, wolves: 20, raptors: 20, krugs: 20, dragon: 150, drovalt: 360 };
// Drovalt Dragon: after it is slain it hovers over the killer's base and flaps its wings 3 times. Each flap sends a curved magic wave across the whole map.
//   flap 1 (+10s) : enemies (heroes + minions) lose 10% of CURRENT hp
//   flap 2 (+30s) : allies (heroes + minions) heal 30% of MISSING hp, allied heroes restore 20% of MISSING mana
//   flap 3 (+60s) : enemies lose 30% of CURRENT hp, anyone at/below 30% of MAX hp is executed; allies caught by the wave gain +60 damage for buffDur seconds
const DV = { t: [10, 30, 60], windup: .8, speed: 62, reach: 430, buffDur: 60, buffDmg: 60, stay: 6 };
// Units standing inside a tree/stone grove can only be seen by the enemy for a few seconds after a hero spell/attack connects (either way).
// true = enemies that stand inside the SAME bush / tree / grove see each other (you are revealed if an enemy is in your cover).
const GROVE_SHARED_SIGHT = true, REVEAL_SECS = 3;
const BUSH_HALF = [[-55, -30, 5], [-92, 45, 6], [-30, 10, 4.5], [-14, -14, 4]];

// ---- static map build (shared by every room) ----
const GN = 150, CS = 2, GO = 150, grid = new Uint8Array(GN * GN);
const cellOf = v => Math.floor((v + GO) / CS);
const blockedCell = (i, j) => i < 0 || j < 0 || i >= GN || j >= GN || grid[j * GN + i] === 1;
const blockedAt = (x, z) => blockedCell(cellOf(x), cellOf(z));
function distSeg(px, pz, ax, az, bx, bz) { const vx = bx - ax, vz = bz - az, l2 = vx * vx + vz * vz; let t = l2 ? ((px - ax) * vx + (pz - az) * vz) / l2 : 0; t = clamp(t, 0, 1); return hyp(px - ax - vx * t, pz - az - vz * t); }
function distPoly(px, pz, poly) { let d = 1e9; for (let i = 0; i < poly.length - 1; i++) d = Math.min(d, distSeg(px, pz, poly[i][0], poly[i][1], poly[i + 1][0], poly[i + 1][1])); return d; }
const ROCKS = [];
(function buildMap() {
  for (let j = 0; j < GN; j++) for (let i = 0; i < GN; i++) { const x = i * CS - GO + 1, z = j * CS - GO + 1; if (Math.abs(x) > 146 || Math.abs(z) > 146) grid[j * GN + i] = 1; }
  for (const [ln, poly] of Object.entries(LANES)) {
    const half = LANE_W / 2 + 2.4;
    for (let i = 0, k = 0; i < poly.length - 1; i++) {
      const [ax, az] = poly[i], [bx, bz] = poly[i + 1], L = hyp(bx - ax, bz - az), n = Math.max(1, Math.round(L / 6)), dx = (bx - ax) / L, dz = (bz - az) / L;
      for (let s = 0; s < n; s++, k++) {
        const px = ax + (bx - ax) * s / n, pz = az + (bz - az) * s / n;
        for (const side of [-1, 1]) {
          if ((k + (side > 0 ? 3 : 0)) % 8 >= 6) continue;                          // gaps = jungle entrances
          const x = px - dz * half * side, z = pz + dx * half * side;
          if (hyp(x - NEX[0][0], z - NEX[0][1]) < 38 || hyp(x - NEX[1][0], z - NEX[1][1]) < 38) continue;
          let bad = false; for (const [o, p2] of Object.entries(LANES)) if (o !== ln && distPoly(x, z, p2) < LANE_W / 2 + 3.5) bad = true;
          if (bad || Math.abs(x) > 143 || Math.abs(z) > 143) continue;

                  ROCKS.push([r1(x), r1(z), r1(3.1 + ((k * 7 + side * 3) % 5) * .16)]);
        }
      }
    }
  }
  for (const [x, z, r] of ROCKS) for (let j = cellOf(z - r - 1); j <= cellOf(z + r + 1); j++) for (let i = cellOf(x - r - 1); i <= cellOf(x + r + 1); i++)
    if (i >= 0 && j >= 0 && i < GN && j < GN && hyp(i * CS - GO + 1 - x, j * CS - GO + 1 - z) < r + .6) grid[j * GN + i] = 1;
})();
const BUSHES = (() => { const a = [], seen = new Set(); for (const [x, z, r] of BUSH_HALF) for (const f of [p => p, neg, ref2, p => neg(ref2(p))]) { const q = f([x, z]), k = Math.round(q[0]) + ',' + Math.round(q[1]); if (!seen.has(k)) { seen.add(k); a.push([q[0], q[1], r]); } } return a; })();
const CAMPS = (() => { const a = []; for (const [k, x, z] of CAMP_BASE) for (const [kk, p] of [[k, [x, z]], [CAMP_MIR[k], ref2([x, z])]]) { a.push([kk, p[0], p[1]]); a.push([kk, -p[0], -p[1]]); } a.push(['dragon', 45, 45], ['drovalt', -45, -45]); return a; })();
// ---- hiding groves: dense trees / stone clusters in the jungle (type 1 = trees, 2 = stones). Units inside are hidden unless the enemy has an ally nearby/inside. ----
(function buildGroves() {
  let a = 424242; const rn = () => (a = (a * 16807) % 2147483647) / 2147483647, mk = [p => p, neg, ref2, p => neg(ref2(p))], list = [];
  for (let tries = 0, n = 0; tries < 6000 && n < 6; tries++) {
    const x = (rn() * 2 - 1) * 135, z = (rn() * 2 - 1) * 135, r = 5.5 + rn() * 2.5, type = n % 3 === 2 ? 2 : 1;
    if (Math.abs(x - z) < 26 || Math.abs(x + z) < 18 || blockedAt(x, z)) continue;
    const imgs = mk.map(f => f([x, z])); let bad = false;
    for (const [px, pz] of imgs) {
      if (hyp(px - NEX[0][0], pz - NEX[0][1]) < 48 || hyp(px - NEX[1][0], pz - NEX[1][1]) < 48) bad = true;
      for (const poly of Object.values(LANES)) if (distPoly(px, pz, poly) < LANE_W / 2 + r + 4) bad = true;
      for (const c of CAMPS) if (hyp(px - c[1], pz - c[2]) < r + 10) bad = true;
      for (const b of BUSHES) if (hyp(px - b[0], pz - b[1]) < b[2] + r + 4) bad = true;
    }
    if (bad) continue; n++;
    for (const [px, pz] of imgs) BUSHES.push([Math.round(px), Math.round(pz), Math.round(r * 10) / 10, type]);
  }
})();
// walking helpers
function lineClear(ax, az, bx, bz) { const L = hyp(bx - ax, bz - az), n = Math.ceil(L / 1); for (let i = 1; i <= n; i++) { const t = i / n; if (blockedAt(ax + (bx - ax) * t, az + (bz - az) * t)) return false; } return true; }
function nearestFree(i, j) { for (let r = 0; r < 12; r++) for (let dj = -r; dj <= r; dj++) for (let di = -r; di <= r; di++) if (Math.max(Math.abs(di), Math.abs(dj)) === r && !blockedCell(i + di, j + dj)) return [i + di, j + dj]; return null; }
function findPath(sx, sz, gx, gz) {
  if (lineClear(sx, sz, gx, gz)) return [[gx, gz]];
  const si = cellOf(sx), sj = cellOf(sz); let gi = cellOf(gx), gj = cellOf(gz);
  if (blockedCell(gi, gj)) { const f = nearestFree(gi, gj); if (!f) return []; [gi, gj] = f; }
  const open = [], g = new Map(), from = new Map(), key = (i, j) => j * GN + i, h = (i, j) => { const dx = Math.abs(i - gi), dj = Math.abs(j - gj); return Math.max(dx, dj) + .414 * Math.min(dx, dj); };
  const push = (f, k) => { open.push([f, k]); let c = open.length - 1; while (c > 0) { const p = (c - 1) >> 1; if (open[p][0] <= open[c][0]) break; [open[p], open[c]] = [open[c], open[p]]; c = p; } };
  const pop = () => { const top = open[0], last = open.pop(); if (open.length) { open[0] = last; let c = 0; for (;;) { let l = c * 2 + 1, r = l + 1, m = c; if (l < open.length && open[l][0] < open[m][0]) m = l; if (r < open.length && open[r][0] < open[m][0]) m = r; if (m === c) break; [open[m], open[c]] = [open[c], open[m]]; c = m; } } return top; };
  const sk = key(si, sj); g.set(sk, 0); push(h(si, sj), sk); let found = false, it = 0;
  while (open.length && it++ < 6000) {
    const [, k] = pop(), ci = k % GN, cj = (k / GN) | 0; if (ci === gi && cj === gj) { found = true; break; }
    for (let dj = -1; dj <= 1; dj++) for (let di = -1; di <= 1; di++) {
      if (!di && !dj) continue; const ni = ci + di, nj = cj + dj; if (blockedCell(ni, nj)) continue;
      if (di && dj && (blockedCell(ci + di, cj) || blockedCell(ci, cj + dj))) continue;
      const nk = key(ni, nj), ng = g.get(k) + (di && dj ? 1.414 : 1); if (g.has(nk) && g.get(nk) <= ng) continue;
      g.set(nk, ng); from.set(nk, k); push(ng + h(ni, nj), nk);
    }
  }
  if (!found) return [];
  const pts = []; let k = key(gi, gj); while (k !== sk) { pts.push([(k % GN) * CS - GO + 1, ((k / GN) | 0) * CS - GO + 1]); k = from.get(k); } pts.reverse();
  const out = []; let cx = sx, cz = sz, i = 0;        // string pulling
  while (i < pts.length) { let j = pts.length - 1; while (j > i && !lineClear(cx, cz, pts[j][0], pts[j][1])) j--; out.push(pts[j]); cx = pts[j][0]; cz = pts[j][1]; i = j + 1; }
  if (blockedAt(gx, gz) === false && out.length) out[out.length - 1] = [gx, gz];
  return out;
}
function stepMove(u, dx, dz, d) {
  const nx = u.x + dx * d, nz = u.z + dz * d;
  if (!blockedAt(nx, nz)) { u.x = nx; u.z = nz; return true; }
  if (!blockedAt(nx, u.z)) { u.x = nx; return true; }
  if (!blockedAt(u.x, nz)) { u.z = nz; return true; }
  return false;
}

// ============================================================ game
const need = l => 200 + 90 * l;
// ---- single hiding trees (type 3): leafy trees on the green half, bare trees on the dark half (client decides by side). Standing inside one hides you. ----
(function buildTreeCover() {
  let a = 777001; const rn = () => (a = (a * 16807) % 2147483647) / 2147483647, mk = [p => p, neg, ref2, p => neg(ref2(p))];
  for (let tries = 0, n = 0; tries < 30000 && n < 14; tries++) {
    const x = (rn() * 2 - 1) * 138, z = (rn() * 2 - 1) * 138, r = 3.2;
    if (Math.abs(x - z) < 24 || Math.abs(x + z) < 14 || blockedAt(x, z)) continue;
    const imgs = mk.map(f => f([x, z])); let bad = false;
    for (let i = 0; i < 4 && !bad; i++) {
      const [px, pz] = imgs[i];
      if (hyp(px - NEX[0][0], pz - NEX[0][1]) < 48 || hyp(px - NEX[1][0], pz - NEX[1][1]) < 48 || blockedAt(px, pz)) bad = true;
      for (const poly of Object.values(LANES)) if (distPoly(px, pz, poly) < LANE_W / 2 + r + 3.5) bad = true;
      for (const c of CAMPS) if (hyp(px - c[1], pz - c[2]) < r + 9) bad = true;
      for (const b of BUSHES) if (hyp(px - b[0], pz - b[1]) < b[2] + r + (b[3] === 3 ? 9 : 3.5)) bad = true;
      for (let j = i + 1; j < 4; j++) if (hyp(px - imgs[j][0], pz - imgs[j][1]) < 14) bad = true;
    }
    if (bad) continue; n++;
    for (const [px, pz] of imgs) BUSHES.push([Math.round(px), Math.round(pz), r, 3]);
  }
})();
const MAP_MSG = (() => ({ lanes: LANES, nex: NEX, fount: FOUNT, fr: FR, rocks: ROCKS, bushes: BUSHES, camps: CAMPS, lw: LANE_W }))();
const DEFS_MSG = JSON.stringify({ ch: CH.map(c => ({ n: c.n, role: c.role, col: c.col, rng: c.rng, ms: c.ms, hp: c.hp[0], ad: c.ad[0] })), sp: SPELLS.map(x => ({ n: x.n, ic: x.ic, k: x.k, cd: x.cd, mp: x.mp, rng: x.rng || 0, r: x.r || 0, w: x.w || 0, dist: x.dist || 0, col: x.col, d: x.d, lv: x.lv || 1, core: x.core || 0, torn: x.torn ? 1 : 0, n3: x.cnt || 1, spread: x.spread || 0, sr: x.splash || x.endBurst || x.aoe || (x.land ? x.land.r : 0) || x.share || 0, ec: x.echo ? 1 : 0 })), items: ITEMS });

class Game {
  constructor(id) {
    this.id = id; this.players = new Map(); this.born = Date.now(); this.idle = 0; this.reset();
  }
  reset() {
    this.t = 0; this.clk = this.clk || 0; this.phase = 'lobby'; this.pre = PRE; this.nid = 1; this.winner = -1; this.endT = 0; this.tk = 0;
    this.minions = []; this.mons = []; this.blds = []; this.pj = []; this.zn = []; this.q = []; this.traps = []; this.bhs = []; this.camps = []; this.spawnQ = [];
    this.wave = 0; this.nextWave = 20; this.kills = [0, 0]; this.drag = [0, 0]; this.dvBuff = [0, 0]; this.dvs = []; this.dws = []; this.firstBlood = false; this.msg = [[], []];
    this.vs = [[], []]; this.goldT = 0; this.heroes = [];
    for (const team of [0, 1]) for (const [k, ln, tier, x, z] of BLD_BLUE) {
      const p = team ? neg([x, z]) : [x, z];
      const b = { id: this.nid++, kind: k, team, lane: ln, tier, x: p[0], z: p[1], alive: true, atkT: 0, tg: 0, stk: 0, ar: 45, mr: 45, respT: 0 };
      b.maxhp = b.hp = k === 'i' ? 2500 : tier === 0 ? 2800 : tier === 1 ? 3000 : tier === 2 ? 3200 : 2400; b.r = k === 'i' ? 3 : 2.6; this.blds.push(b);
    }
    for (const team of [0, 1]) { const p = NEX[team]; this.blds.push({ id: this.nid++, kind: 'n', team, lane: 'nex', tier: 9, x: p[0], z: p[1], alive: true, hp: 14000, maxhp: 14000, ar: 95, mr: 95, r: 4.5 }); }
    for (const b of this.blds) { b.range = 16; b.dmg = b.kind === 't' ? 125 : 0; }
    for (let i = 0; i < CAMPS.length; i++) { const [kind, x, z] = CAMPS[i]; this.camps.push({ kind, x, z, mons: [], respT: CAMP_FIRST[kind], id: i }); }
    for (const p of this.players.values()) { this.heroes.push(p.hero); if (p.hero && p.hero.id >= this.nid) this.nid = p.hero.id + 1; }   // FIX: never hand out an id a returning human hero already owns
    for (const team of [0, 1]) for (let s = 0; s < 5; s++) if (!this.heroes.some(h => h.team === team && h.slot === s)) this.heroes.push(this.mkHero(team, s, Math.floor(Math.random() * CH.length), 'Bot ' + CH[0].n, true));
    for (const h of this.heroes) { const hum = h.p; if (hum) this.resetHero(h); }
    for (const h of this.heroes) if (h.bot && !h.fresh) this.resetHero(h);
    this.ann('welcome');
  }
  mkHero(team, slot, ch, name, bot) {
    const h = { id: this.nid++, cls: 'h', team, slot, ch, name, bot, p: null, fresh: true };
    h.lane = ['mid', 'top', 'bot', 'bot', 'top'][slot]; this.resetHero(h, true); h.fresh = false;
    if (bot) h.name = ['Nova', 'Ember', 'Zephyr', 'Onyx', 'Sage', 'Rook', 'Ivy', 'Flux', 'Dusk', 'Vex'][(this.nid + slot) % 10] + ' (bot)';
    return h;
  }
  resetHero(h) {
    Object.assign(h, { lvl: +process.env.START_LVL || 1, xp: 0, gold: 500 + Math.min(2500, Math.floor(this.t * 2)), items: [], k: 0, d: 0, a: 0, cs: 0, dead: false, respT: 0, x: 0, z: 0, f: 0, path: [], chase: 0, dir: null, dirT: 0, atkT: 0,
      cd: new Array(12).fill(0), stun: 0, root: 0, air: 0, bn: null, kb: null, wardT: 0, fx: {}, slow: [0, 0], haste: [0, 0], sh: [0, 0], rc: 0, buffs: {}, dash: null, hitBy: new Map(), streak: 0, mk: 0, mkT: 0, hz: false, hzT: 0, pot: 0, potT: 0, rev: [0, 0], dirty: true, lastDmg: -9, tcd: 0, stk: 0, tgt: 0, fresh: false });
    this.calc(h); h.hp = h.maxhp; h.mp = h.maxmp;
    const f = FOUNT[h.team], a = h.slot * 1.26; h.x = f[0] + Math.cos(a) * 5 * (h.team ? -1 : 1) * (.6 + h.slot * .12); h.z = f[1] + Math.sin(a) * 5 * (h.team ? -1 : 1) * (.6 + h.slot * .12);
    h.f = h.team ? Math.PI * .75 : -Math.PI * .25;
  }
  calc(h) {
    const c = CH[h.ch], L = h.lvl - 1, s = { ap: 0, hp: 0, ar: 0, mr: 0, mp: 0, ms: 0, hpr: 0, cdr: 0, mpen: 0, apPct: 0, ad: 0 }, fx = {};
    for (const it of h.items) if (it != null) { const st = ITEMS[it][3]; for (const k in st) { if (k in s) s[k] += st[k]; else fx[k] = (fx[k] || 0) + st[k]; } }
    h.fx = fx;
    const B = h.buffs, bonusAp = (B.dv > this.t ? DV.buffDmg : 0), dm = 1 + .05 * this.drag[h.team];
    h.maxhp = Math.round((c.hp[0] + c.hp[1] * L + s.hp) * (1 + .03 * this.drag[h.team]));
    h.maxmp = Math.round(c.mp[0] + c.mp[1] * L + s.mp);
    h.ap = Math.round((s.ap + bonusAp) * (1 + s.apPct)); h.ad = (c.ad[0] + c.ad[1] * L + s.ad + (B.dv > this.t ? DV.buffDmg : 0)) * dm * (B.red > this.t ? 1.12 : 1);
    h.ar = c.ar[0] + c.ar[1] * L + s.ar; h.mr = c.mr[0] + c.mr[1] * L + s.mr; h.ms0 = c.ms + s.ms; h.hpr = 1.2 + L * .35 + s.hpr; h.mpr = 2.2 + L * .22 + (B.blue > this.t ? 3 : 0);
    h.cdr = Math.min(.4, s.cdr + (B.blue > this.t ? .1 : 0)); h.mpen = s.mpen; h.dmgMul = dm * (B.red > this.t ? 1.1 : 1);
    if (h.hp > h.maxhp) h.hp = h.maxhp; h.dirty = false;
  }
  addHuman(p, name, ch) {
    const cnt = [0, 0]; for (const h of this.heroes) if (h.p) cnt[h.team]++;
    const team = cnt[0] <= cnt[1] ? 0 : 1;
    let h = this.heroes.filter(q => q.team === team && q.bot).sort((a, b) => a.slot - b.slot)[0];
    if (!h) { team === 0 ? 1 : 0; h = this.heroes.filter(q => q.bot).sort((a, b) => a.slot - b.slot)[0]; }
    if (!h) return null;
    h.bot = false; h.p = p; p.hero = h; h.name = name; h.ch = ch; h.gold = 500 + Math.min(2500, Math.floor(this.t * 2)); h.lane = 'mid'; h.items = []; h.buffs = {}; h.dirty = true; this.calc(h);
    h.hp = h.maxhp; h.mp = h.maxmp; return h;
  }
  dropHuman(p) { const h = p.hero; if (!h) return; h.p = null; h.bot = true; h.name = h.name + ' (bot)'; h.dir = null; this.players.delete(p.id); }
  // ---------- vision ----------
  prepVision() {
    for (const t of [0, 1]) this.vs[t].length = 0;
    for (const h of this.heroes) if (!h.dead) this.vs[h.team].push([h.x, h.z, 24]);
    for (const m of this.minions) this.vs[m.team].push([m.x, m.z, 17]);
    for (const b of this.blds) if (b.alive) this.vs[b.team].push([b.x, b.z, b.kind === 't' ? 20 : 16]);
  }
  // Hero hits reveal BOTH ways: the unit that was hit is revealed to the attacker's team, and the attacker is revealed to the team that was hit.
  reveal(tgt, srcTeam, secs = REVEAL_SECS) { if (!tgt || tgt.team == null || tgt.team === srcTeam) return; if (!tgt.rev) tgt.rev = [0, 0]; tgt.rev[srcTeam] = Math.max(tgt.rev[srcTeam], this.t + secs); }
  inCover(b, x, z) { return (x - b[0]) ** 2 + (z - b[1]) ** 2 < b[2] * b[2]; }
  seen(team, x, z, e) {
    if (e && e.rev && e.rev[team] > this.t) return true;                      // revealed by a spell / attack that just connected
    // 1) line of sight: cliff walls block it completely, so a unit standing behind a wall is hidden (only touching distance is exempt)
    let ok = false; for (const s of this.vs[team]) { const d2 = (s[0] - x) ** 2 + (s[1] - z) ** 2; if (d2 < s[2] * s[2] && (!e || d2 < 2.25 || lineClear(s[0], s[1], x, z))) { ok = true; break; } }
    if (!ok) return false;
    // 2) cover: anyone standing inside a bush / tree / grove is invisible to the enemy until a hit reveals them,
    //    unless an enemy unit stands in the very same cover (then both sides see each other)
    if (e) for (const b of BUSHES) if (this.inCover(b, x, z)) {
      if (!GROVE_SHARED_SIGHT) return false;
      for (const s of this.vs[team]) if (this.inCover(b, s[0], s[1])) return true;
      return false;
    }
    return true;
  }
  // 0 = in the open, 1 = hidden in cover, 2 = in cover but currently revealed to the enemy (for the HUD)
  hideState(h) { for (const b of BUSHES) if (this.inCover(b, h.x, h.z)) { if (h.rev && h.rev[1 - h.team] > this.t) return 2; for (const v of this.vs[1 - h.team]) if (GROVE_SHARED_SIGHT && this.inCover(b, v[0], v[1])) return 2; return 1; } return 0; }
  // ---------- events ----------
  emit(ev, x, z, team) { for (const t of [0, 1]) if (ev.all || team === t || x == null || this.seen(t, x, z)) this.msg[t].push(ev); }
  ann(k, a = {}) { this.emit(Object.assign({ k: 'an', a: k, all: 1 }, a)); }
  // ---------- damage / death ----------
  dealDmg(src, tgt, amt, ty, o = {}) {
    if (tgt.dead || tgt.alive === false || tgt.hp <= 0) return 0;
    if (tgt.kind && !this.targetable(tgt)) return 0;
    if (src && src.cls === 'h' && tgt.cls) this.reveal(tgt, src.team);                       // the target is shown to the attacker
    if (src && src.cls === 'h' && tgt.team != null) this.reveal(src, tgt.team);              // the attacker is shown to whoever it hit
    if (tgt.kind === 'i' || tgt.kind === 't' || tgt.kind === 'n') { tgt.lastHit = this.t; }
    let res = ty === 'm' ? (tgt.mr || 0) : ty === 'p' ? (tgt.ar || 0) : 0;
    if (ty === 'm' && src && src.mpen) res *= 1 - src.mpen;
    if (tgt.kind === 'n' && this.blds.some(q => q.team === tgt.team && q.kind === 'i' && q.alive)) amt *= .65;   // nexus aegis: any standing inhibitor shields the nexus
    amt *= 100 / (100 + Math.max(0, res)); if (src && src.dmgMul) amt *= src.dmgMul;
    if (tgt.cls === 'h') {
      if (tgt.sh[0] > 0 && tgt.sh[1] > this.t) { const a = Math.min(tgt.sh[0], amt); tgt.sh[0] -= a; amt -= a; }
      tgt.rc = 0; tgt.lastDmg = this.t; if (src && src.cls === 'h') tgt.hitBy.set(src.id, this.t);
    }
    amt = Math.max(0, amt); if (amt <= 0) return 0;
    tgt.hp -= amt;
    if (tgt.cls === 'j' && src && src.cls === 'h') { tgt.hit = this.t; if (!tgt.back) { tgt.tg = src.id; for (const o of tgt.camp.mons) if (!o.tg) o.tg = src.id; } }   // FIX: aggro on being hit
    if (tgt.cls === 'h' && tgt.hp > 0 && tgt.fx && tgt.fx.ward && tgt.hp < tgt.maxhp * .3 && this.t > (tgt.wardT || 0)) { tgt.wardT = this.t + 45; tgt.sh = [120 + tgt.ap * .5, this.t + 3]; this.emit({ k: 'ifx', f: 'ward', id: tgt.id, x: r1(tgt.x), z: r1(tgt.z) }, tgt.x, tgt.z); }
    if (ty === 'p' && src && src.cls && tgt.fx && tgt.fx.thorns && !o.noref && tgt.hp > 0 && src.hp > 0) { this.dealDmg(tgt, src, amt * tgt.fx.thorns, 'm', { noref: 1 }); this.emit({ k: 'ifx', f: 'thorn', id: src.id, x: r1(src.x), z: r1(src.z) }, src.x, src.z); }
    if (src && src.cls === 'h' && tgt.cls === 'h') src.hitBy.set(tgt.id, this.t);
    this.emit({ k: 'dm', id: tgt.id, v: Math.round(amt), ty: ty === 'm' ? 1 : ty === 'p' ? 0 : 2, x: r1(tgt.x), z: r1(tgt.z), by: src ? src.id : 0 }, tgt.x, tgt.z);
    if (tgt.hp <= 0) this.kill(tgt, src);
    return amt;
  }
  targetable(b) {
    if (!b.kind) return true;

      if (b.kind === 't' && b.tier > 0 && b.tier < 3) { const prev = this.blds.find(q => q.team === b.team && q.lane === b.lane && q.tier === b.tier - 1); return !prev || !prev.alive; }
    if (b.kind === 't' && b.lane === 'nex') return this.blds.some(q => q.team === b.team && q.kind === 'i' && !q.alive);
    if (b.kind === 'i') { const prev = this.blds.find(q => q.team === b.team && q.lane === b.lane && q.tier === 2); return !prev || !prev.alive; }
    if (b.kind === 'n') return this.blds.filter(q => q.team === b.team && q.lane === 'nex' && q.kind === 't' && q.alive).length === 0;
    return true;
  }
  give(h, g, x, z) { if (!h || h.cls !== 'h') return; h.gold += g; if (h.p) this.to(h.p, { t: 'ev', k: 'gold', v: Math.round(g), x: r1(x), z: r1(z) }); }
  xpTo(team, x, z, xp, near = 30) {
    const rs = this.heroes.filter(h => h.team === team && !h.dead && hyp(h.x - x, h.z - z) < near); if (!rs.length) return;
    for (const h of rs) this.addXp(h, xp / Math.min(2, rs.length) * (rs.length > 1 ? 1.1 : 1));
  }
  addXp(h, xp) { h.xp += xp; while (h.lvl < 15 && h.xp >= need(h.lvl)) { h.xp -= need(h.lvl); h.lvl++; const o = h.maxhp; this.calc(h); h.hp += h.maxhp - o; h.mp = Math.min(h.maxmp, h.mp + 40); this.emit({ k: 'lv', id: h.id, v: h.lvl, x: r1(h.x), z: r1(h.z) }, h.x, h.z); } }
  kill(u, src) {
    if (u.cls === 'h') return this.killHero(u, src);
    const killer = src && src.cls === 'h' ? src : null, st = src ? src.team : -1;
    if (u.kind) {    // building
      u.alive = false; u.hp = 0; const team = 1 - u.team;
      this.emit({ k: 'bd', id: u.id, kind: u.kind, team: u.team, lane: u.lane }, null, null);
      for (const h of this.heroes) if (h.team === team) { if (h === killer) this.give(h, u.kind === 't' ? 250 : 50, u.x, u.z); else this.give(h, u.kind === 't' ? 70 : 20, u.x, u.z); }
      if (u.kind === 'i') u.respT = 240;
      if (u.kind === 'n') { this.phase = 'end'; this.winner = team; this.endT = 22; this.ann('end', { w: team }); this.sendScore(); }
      return;
    }
    if (u.cls === 'm') {      // minion
      const idx = this.minions.indexOf(u); if (idx >= 0) this.minions.splice(idx, 1);
      if (killer) { killer.cs++; this.give(killer, [20, 15, 50, 40][u.kd] * (1 + this.wave * .015), u.x, u.z); }
      this.xpTo(1 - u.team, u.x, u.z, [60, 45, 90, 90][u.kd] * (1 + this.wave * .02), 32);
      return;
    }
    if (u.cls === 'j') {      // jungle monster
      const idx = this.mons.indexOf(u); if (idx >= 0) this.mons.splice(idx, 1); const c = u.camp, d = MON[u.type]; c.mons = c.mons.filter(m => m !== u);
      if (killer) { killer.cs++; this.give(killer, d[6], u.x, u.z); this.addXp(killer, d[7]); }
      const buff = d[8];
      if (buff && killer) {
        if (buff === 'blue' || buff === 'red') { killer.buffs[buff] = this.t + 120; killer.dirty = true; this.emit({ k: 'buff', id: killer.id, b: buff }, killer.x, killer.z, killer.team); }
        if (buff === 'dragon') { this.drag[st] = Math.min(4, this.drag[st] + 1); for (const h of this.heroes) { if (h.team === st) { h.dirty = true; if (h !== killer) this.give(h, 50, u.x, u.z); } } this.ann('dragon', { w: st, n: this.drag[st] }); }
        if (buff === 'drovalt') { for (const h of this.heroes) if (h.team === st && h !== killer) this.give(h, 150, u.x, u.z); this.startDrovalt(st); }
      }
      if (!c.mons.length) c.respT = CAMP_RESP[c.kind];
    }
  }
  killHero(v, src) {
    v.dead = true; v.hp = 0; v.respT = clamp(5 + v.lvl * 2.4 + this.t / 60 * .5, 6, 50); v.d++; v.rc = 0; v.dash = null; v.path = []; v.chase = 0; v.dir = null;
    const killer = src && src.cls === 'h' ? src : null, st = src ? src.team : 1 - v.team;
    const assists = this.heroes.filter(h => h.team === st && h !== killer && v.hitBy.has(h.id) && this.t - v.hitBy.get(h.id) < 10);
    let first = false, extra = '', shut = v.streak >= 3;
    if (killer) {
      killer.k++; this.kills[killer.team]++; killer.streak++;
      if (!this.firstBlood) { this.firstBlood = true; first = true; }
      killer.mk = (this.t - killer.mkT < 9) ? killer.mk + 1 : 1; killer.mkT = this.t;
      this.give(killer, 300 + (shut ? 150 : 0) + v.streak * 20, v.x, v.z); this.addXp(killer, 100 + v.lvl * 25);
      for (const a of assists) { a.a++; this.give(a, 150, v.x, v.z); this.addXp(a, 60); }
    } else { this.kills[st] = (this.kills[st] || 0) + 1; }
    this.emit({ k: 'kill', v: v.id, vn: v.name, vt: v.team, kid: killer ? killer.id : 0, kn: killer ? killer.name : (src && src.cls === 'm' ? 'Minions' : src && src.cls === 'dv' ? 'Drovalt Dragon' : src && src.kind ? 'Turret' : 'Monster'), kt: st, as: assists.map(a => a.id), first, shut, mk: killer ? killer.mk : 0, sp: killer ? killer.streak : 0, x: r1(v.x), z: r1(v.z) }, null, null);
    v.streak = 0;
    if (this.heroes.filter(h => h.team === v.team && !h.dead).length === 0) this.ann('ace', { w: st });
  }
  // ---------- helpers ----------
  foes(team) { return this.heroes.filter(h => h.team !== team && !h.dead).concat(this.minions.filter(m => m.team !== team), this.mons, this.blds.filter(b => b.team !== team && b.alive && this.targetable(b))); }
  allUnits() { return this.heroes.filter(h => !h.dead).concat(this.minions, this.mons); }
  byId(id) { return this.heroes.find(h => h.id === id) || this.minions.find(m => m.id === id) || this.mons.find(m => m.id === id) || this.blds.find(b => b.id === id); }
  to(p, o) { if (p && p.ws && p.ws.readyState === 1 && (o.t !== 's' || p.ws.bufferedAmount < 262144)) { try { p.ws.send(JSON.stringify(o)); } catch (e) {} } }
  // ---------- spells ----------
  cast(h, i, ax, az, tid) {
    if (h.dead || h.stun > this.t || i < 0 || i >= SPELLS.length || this.phase !== 'play') return;
    const ab = SPELLS[i]; if (h.cd[i] > this.t || h.mp < ab.mp) return;
    if (h.lvl < (ab.lv || 1)) { if (h.p) this.to(h.p, { t: 'ev', k: 'msg', s: ab.n + ' unlocks at level ' + ab.lv }); return; }
    let dx = ax - h.x, dz = az - h.z, dl = hyp(dx, dz); if (dl < .01) { dx = Math.cos(h.f); dz = Math.sin(h.f); dl = 1; }
    dx /= dl; dz /= dl; const L = h.lvl - 1, fxs = h.fx || {};
    const dmg = ab.dmg ? ab.dmg[0] + ab.dmg[1] * L + (ab.ap || 0) * h.ap : 0;
    h.mp -= ab.mp; if (fxs.mref) h.mp = Math.min(h.maxmp, h.mp + ab.mp * fxs.mref);
    h.cd[i] = this.t + ab.cd * (1 - h.cdr); h.rc = 0; h.f = Math.atan2(dz, dx);
    if (fxs.surge) { h.haste = [Math.max(h.haste[1] > this.t ? h.haste[0] : 0, 25), this.t + 1.5]; this.emit({ k: 'ifx', f: 'surge', id: h.id, x: r1(h.x), z: r1(h.z) }, h.x, h.z); }
    const fx = { k: 'cast', sk: h.skin | 0, id: h.id, i, c: h.ch, x: r1(h.x), z: r1(h.z), dx: r1(dx), dz: r1(dz) };
    switch (ab.k) {
      case 'line': {
        const n = ab.cnt || 1, sp = ab.spread || 0;
        for (let q = 0; q < n; q++) { const a = Math.atan2(dz, dx) + (q - (n - 1) / 2) * sp, ddx = Math.cos(a), ddz = Math.sin(a);
          this.pj.push({ id: this.nid++, team: h.team, o: h, x: h.x + ddx * 1.5, z: h.z + ddz * 1.5, dx: ddx, dz: ddz, spd: ab.spd, left: ab.rng, w: ab.w, dmg, ty: ab.ty || 'm', ab, col: ab.col, hit: new Set(), c: h.ch, i, ox: h.x, oz: h.z, wait: ab.chg || 0 }); }
        break;
      }
      case 'circle': {
        const R = Math.min(dl, ab.rng); const x = h.x + dx * R, z = h.z + dz * R; fx.ax = r1(x); fx.az = r1(z); fx.r = ab.r; fx.delay = ab.delay;
        this.zn.push({ id: this.nid++, team: h.team, o: h, x, z, r: ab.r, t: ab.delay, dmg, ty: ab.ty, ab }); break;
      }
      case 'trap': {
        const R = Math.min(dl, ab.rng); const x = h.x + dx * R, z = h.z + dz * R; fx.ax = r1(x); fx.az = r1(z); fx.r = ab.r;
        if (this.traps.filter(tr => tr.o === h).length >= 3) this.traps.splice(this.traps.findIndex(tr => tr.o === h), 1);
        this.traps.push({ id: this.nid++, team: h.team, o: h, x, z, r: ab.r, arm: this.t + ab.arm, until: this.t + ab.life, dmg, ab }); break;
      }
      case 'bh': {
        const R = Math.min(dl, ab.rng); const x = h.x + dx * R, z = h.z + dz * R; fx.ax = r1(x); fx.az = r1(z); fx.r = ab.r;
        this.bhs.push({ id: this.nid++, team: h.team, o: h, x, z, r: ab.r, core: ab.core, t0: this.t, until: this.t + ab.life + 1.2, life: ab.life, eD: ab.dEdge[0] + ab.dEdge[1] * L + ab.ap * h.ap, cD: ab.dCore[0] + ab.dCore[1] * L + ab.ap * h.ap, pE: ab.pctE, pC: ab.pctC, acc: 0 }); break;
      }
      case 'flash': {
        let d = 0; while (d < ab.dist && !blockedAt(h.x + dx * (d + .6), h.z + dz * (d + .6))) d += .6; fx.fx = r1(h.x); fx.fz = r1(h.z); h.x += dx * d; h.z += dz * d; h.path = []; h.chase = 0; fx.ax = r1(h.x); fx.az = r1(h.z);
        if (ab.land) { const ln = ab.land; this.applyArea(h, h.x, h.z, { dmg: ln.dmg, r: ln.r, kb: ln.kb, slow: ln.slow, ty: 'm' }, ln.dmg[0] + ln.dmg[1] * L + (ln.ap || 0) * h.ap); this.emit({ k: 'trg', x: r1(h.x), z: r1(h.z), r: ln.r, c: ab.col }, h.x, h.z); }
        break;
      }
      case 'shield': { const sv = ab.sh[0] + ab.sh[1] * L + (ab.ap || 0) * h.ap; h.sh = [sv, this.t + ab.dur];
        if (ab.share) { for (const a of this.heroes) if (a !== h && a.team === h.team && !a.dead && hyp(a.x - h.x, a.z - h.z) < ab.share && !(a.sh[1] > this.t && a.sh[0] >= sv * .55)) { a.sh = [sv * .55, this.t + ab.dur]; a.dirty = true; } this.emit({ k: 'trg', x: r1(h.x), z: r1(h.z), r: ab.share, c: ab.col }, h.x, h.z); } break; }
    }
    this.emit(fx, h.x, h.z, h.team);
  }
  knock(e, ox, oz, dist) { let dx = e.x - ox, dz = e.z - oz; const l = hyp(dx, dz) || 1; dx /= l; dz /= l; if (e.kind) return; e.kb = { dx, dz, left: dist }; if (e.cls === 'h') { e.path = []; e.dash = null; } }
  stepKb(u, dt) { const k = u.kb, st = Math.min(k.left, 32 * dt); const ok = stepMove(u, k.dx, k.dz, st); k.left -= st; if (k.left <= .01 || !ok) u.kb = null; }
  heal(a, v) { v = Math.min(v, a.maxhp - a.hp); if (v <= 0) return; a.hp += v; this.emit({ k: 'hl', id: a.id, v: Math.round(v), x: r1(a.x), z: r1(a.z) }, a.x, a.z, a.team); }
  applyArea(h, x, z, ab, dmg) {
    if (!ab.dmg) return;
    for (const e of this.foes(h.team)) if (e.kind ? hyp(e.x - x, e.z - z) < ab.r + e.r : hyp(e.x - x, e.z - z) < ab.r + (e.rad || .8)) this.hitEffects(h, e, ab, dmg, { ox: x, oz: z });
  }
  hitEffects(h, e, ab, dmg, o = {}) {
    const t = this.t, fx = h.fx || {}; let d = dmg, tag = null;
    if (e.maxhp && fx.exec && e.hp / e.maxhp < .35 && d > 0) { d *= 1 + fx.exec; tag = 'exec'; }
    if (fx.combo && d > 0 && ((e.stun || 0) > t || (e.slow && e.slow[1] > t) || (e.root || 0) > t)) { d *= 1 + fx.combo; tag = 'combo'; }
    const dealt = d > 0 ? this.dealDmg(h, e, d, ab.ty || 'm') : 0;
    if (tag && dealt > 0) this.emit({ k: 'ifx', f: tag, id: e.id, x: r1(e.x), z: r1(e.z) }, e.x, e.z);
    if (dealt > 0 && fx.vamp) { this.heal(h, dealt * fx.vamp * (e.cls === 'h' ? 1 : .33)); this.emit({ k: 'ifx', f: 'vamp', id: h.id, x: r1(h.x), z: r1(h.z) }, h.x, h.z); }
    if (e.hp <= 0 || e.dead) return;
    const hero = e.cls === 'h';
    if (ab.slow && hero) e.slow = [ab.slow[0], t + ab.slow[1]];
    if (fx.chill && hero && !(e.slow && e.slow[1] > t && e.slow[0] >= 20)) { e.slow = [20, t + 1.5]; this.emit({ k: 'ifx', f: 'chill', id: e.id, x: r1(e.x), z: r1(e.z) }, e.x, e.z); }
    if (ab.stun) e.stun = Math.max(e.stun || 0, t + (hero ? ab.stun : ab.stun * .6));
    if (ab.root) { e.root = Math.max(e.root || 0, t + ab.root); }
    if (fx.burn && d > 0) { e.bn = [fx.burn + h.ap * .03, t + 3, h, 0]; this.emit({ k: 'ifx', f: 'burn', id: e.id, x: r1(e.x), z: r1(e.z) }, e.x, e.z); }
    if (ab.kb) this.knock(e, o.ox != null ? o.ox : h.x, o.oz != null ? o.oz : h.z, ab.kb);
  }
  // ---------- minions ----------
  spawnWave() {
    this.wave++; const w = this.wave, cannon = w % 3 === 0;
    for (const team of [0, 1]) for (const ln of LNAMES) {
      const list = [0, 0, 0, 1, 1, 1]; if (cannon) list.splice(3, 0, 2);
      const sup = this.blds.some(b => b.team === 1 - team && b.kind === 'i' && b.lane === ln && !b.alive); if (sup) list.push(3);
      list.forEach((kd, i) => this.spawnQ.push({ t: this.t + i * .7, team, ln, kd }));
    }
    if (w === 1) this.ann('minions');
  }
  mkMinion(team, ln, kd) {
    const path = LANES[ln].map(p => p.slice()); if (team) path.reverse();
    const sc = 1 + this.wave * .03, bb = 1, hp = [480, 300, 830, 1050][kd] * sc * bb;
    const m = { id: this.nid++, cls: 'm', kd, team, ln, path, wp: 1, x: path[0][0] + rnd(-2, 2), z: path[0][1] + rnd(-2, 2), hp, maxhp: hp, dmg: [14, 22, 42, 55][kd] * sc * bb, range: [2.6, 10, 11, 4][kd], ar: [8, 0, 14, 25][kd] + this.wave * .5, mr: [0, 0, 0, 20][kd], spd: 5.2, atkT: 0, tg: 0, f: 0, rad: .9 + (kd >= 2 ? .5 : 0), stun: 0 };
    this.minions.push(m);
  }
  // ---------- jungle ----------
  spawnCamp(c) {
    c.mons = []; for (const [type, ox, oz] of CAMP_COMP[c.kind]) {
      const d = MON[type], hpS = 1 + this.t / 1800;
      const m = { id: this.nid++, cls: 'j', type, camp: c, x: c.x + ox, z: c.z + oz, hx: c.x + ox, hz: c.z + oz, hp: d[0] * hpS, maxhp: d[0] * hpS, dmg: d[1], range: d[2] + (c.kind === 'drovalt' ? 3 : 0), rate: d[3], rad: d[4], spd: d[5], ar: c.kind === 'drovalt' ? 60 : 20, mr: c.kind === 'drovalt' ? 60 : 20, atkT: 0, tg: 0, f: Math.random() * 6, stun: 0, aggro: 0, back: false };
      c.mons.push(m); this.mons.push(m);
    }
  }
  // ---------- main tick ----------
  tick(dt) {
        this.tk++; this.clk += dt; if (this.phase === 'end') { this.endT -= dt; if (this.endT <= 0) this.reset(); this.flushHeroes(dt); return; }
    if (this.phase === 'lobby') { this.pre -= dt; if (this.pre <= 0) { this.phase = 'play'; this.ann('start'); } for (const h of this.heroes) { if (!h.bot) this.tickHero(h, dt); else if (!h.dead) this.regenBase(h, dt); } return; }
    this.t += dt; const t = this.t;
    this.prepVision();
    this.goldT += dt; if (this.goldT >= 1) { this.goldT -= 1; for (const h of this.heroes) if (!h.dead) h.gold += 2.2; }
    if (t >= this.nextWave) { this.nextWave += 30; this.spawnWave(); }
    for (let i = this.spawnQ.length - 1; i >= 0; i--) if (this.spawnQ[i].t <= t) { const s = this.spawnQ.splice(i, 1)[0]; this.mkMinion(s.team, s.ln, s.kd); }
    for (const c of this.camps) if (!c.mons.length) { c.respT -= dt; if (c.respT <= 0) this.spawnCamp(c); }
    for (const b of this.blds) if (b.kind === 'n' && b.alive && b.hp < b.maxhp && this.t - (b.lastHit || -99) > 8) b.hp = Math.min(b.maxhp, b.hp + 60 * dt);   // nexus slowly mends if left alone: pushes must be committed
    for (const b of this.blds) if (b.kind === 'i' && !b.alive) { b.respT -= dt; if (b.respT <= 0) { b.alive = true; b.hp = b.maxhp; } }
    // heroes
    for (const h of this.heroes) this.tickHero(h, dt);
    for (const m of this.minions.slice()) this.tickMinion(m, dt);
    for (const m of this.mons.slice()) this.tickMon(m, dt);
    for (const b of this.blds) if (b.kind === 't' && b.alive) this.tickTurret(b, dt);
    this.tickProj(dt); this.tickTraps(dt); this.tickDrovalt(dt);
    for (let i = this.zn.length - 1; i >= 0; i--) { const z = this.zn[i]; z.t -= dt; if (z.t <= 0) { this.zn.splice(i, 1); this.applyArea(z.o, z.x, z.z, z.ab, z.dmg);
        if (z.isEcho) this.emit({ k: 'trg', x: r1(z.x), z: r1(z.z), r: z.r, c: z.ab.col }, z.x, z.z);
        else if (z.ab.echo) this.zn.push({ id: this.nid++, team: z.team, o: z.o, x: z.x, z: z.z, r: z.r * 1.3, t: .9, dmg: z.dmg * z.ab.echo, ty: z.ty, ab: Object.assign({}, z.ab, { stun: 0, kb: 0, slow: null, echo: 0 }), isEcho: true }); } }
    // nexus fountains punish intruders
    for (const h of this.heroes) if (!h.dead && h.team !== 0 && hyp(h.x - FOUNT[0][0], h.z - FOUNT[0][1]) < FR - 2) this.dealDmg(null, h, 500 * dt, 't');
    for (const h of this.heroes) if (!h.dead && h.team !== 1 && hyp(h.x - FOUNT[1][0], h.z - FOUNT[1][1]) < FR - 2) this.dealDmg(null, h, 500 * dt, 't');
  }
  // ---------- Drovalt Dragon ----------
  startDrovalt(team) {
    const f = FOUNT[team];
    this.dvs.push({ id: this.nid++, team, t0: this.t, x: f[0], z: f[1], n: 0 });
    this.ann('drovalt', { w: team });
  }
  tickDrovalt(dt) {
    if (!this.dvs.length && !this.dws.length) return; const t = this.t;
    for (let i = this.dvs.length - 1; i >= 0; i--) {
      const d = this.dvs[i], el = t - d.t0;
      if (d.n < 3 && el >= DV.t[d.n]) {
        d.n++; this.dws.push({ id: this.nid++, kind: d.n, team: d.team, x: d.x, z: d.z, r: 0, delay: DV.windup });
        this.emit({ k: 'dvf', id: d.id, n: d.n, team: d.team, x: d.x, z: d.z, all: 1 });
      }
      if (d.n >= 3 && el > DV.t[2] + DV.windup + DV.stay) this.dvs.splice(i, 1);
    }
    for (let i = this.dws.length - 1; i >= 0; i--) {
      const w = this.dws[i];
      if (w.delay > 0) { w.delay -= dt; continue; }
      const r0 = w.r; w.r += DV.speed * dt; this.waveHit(w, r0, w.r);
      if (w.r > DV.reach) this.dws.splice(i, 1);
    }
  }
  waveHit(w, r0, r1) {
    const t = this.t, src = { cls: 'dv', team: w.team, id: 0 };
    const ring = u => { const d = hyp(u.x - w.x, u.z - w.z); return d >= r0 && d < r1; };
    if (w.kind === 2) {                                                           // healing wave
      for (const u of this.heroes.concat(this.minions)) {
        if (u.team !== w.team || u.dead || u.hp <= 0 || !ring(u)) continue;
        const heal = (u.maxhp - u.hp) * .3; u.hp = Math.min(u.maxhp, u.hp + heal);
        if (u.cls === 'h') u.mp = Math.min(u.maxmp, u.mp + (u.maxmp - u.mp) * .2);
        this.emit({ k: 'dvh', id: u.id, v: Math.round(heal), x: r1x(u.x), z: r1x(u.z) }, u.x, u.z, w.team);
      }
      return;
    }
    const pct = w.kind === 1 ? .1 : .3;
    for (const u of this.heroes.concat(this.minions)) {
      if (u.dead || u.hp <= 0 || !ring(u)) continue;
      if (u.team === w.team) {
        if (w.kind === 3) { if (u.cls === 'h') { u.buffs.dv = t + DV.buffDur; u.dirty = true; } else u.dv = t + DV.buffDur; this.emit({ k: 'dvb', id: u.id, x: r1x(u.x), z: r1x(u.z) }, u.x, u.z, w.team); }
        continue;
      }
      if (w.kind === 3 && u.hp <= u.maxhp * .3) { if (u.cls === 'h') u.sh = [0, 0]; this.emit({ k: 'ifx', f: 'exec', id: u.id, x: r1x(u.x), z: r1x(u.z) }, u.x, u.z); this.dealDmg(src, u, u.hp + 1, 't'); continue; }
      this.dealDmg(src, u, u.hp * pct, 't');
    }
  }
  flushHeroes(dt) { for (const h of this.heroes) { if (!h.dead) this.regenBase(h, dt); } }
  regenBase(h, dt) {
    const f = FOUNT[h.team], inB = hyp(h.x - f[0], h.z - f[1]) < FR;
    if (inB && (h.hp < h.maxhp || h.mp < h.maxmp)) { h.hzT -= dt; h.hz = true; if (h.hzT <= 0) { h.hzT = 1; h.hp = Math.min(h.maxhp, h.hp + h.maxhp * .1); h.mp = Math.min(h.maxmp, h.mp + h.maxmp * .1); this.emit({ k: 'hz', id: h.id, x: r1(h.x), z: r1(h.z) }, h.x, h.z, h.team); } }
    else { h.hz = false; if (!inB) h.hzT = 0; }
  }
  tickHero(h, dt) {
    const t = this.t;
    if (h.dead) { h.respT -= dt; if (h.respT <= 0) { h.dead = false; const f = FOUNT[h.team]; h.x = f[0] + rnd(-4, 4); h.z = f[1] + rnd(-4, 4); this.calc(h); h.hp = h.maxhp; h.mp = h.maxmp; h.stun = 0; h.root = 0; h.air = 0; h.bn = null; h.kb = null; h.slow = [0, 0]; h.sh = [0, 0]; h.hitBy.clear(); this.emit({ k: 'resp', id: h.id, x: r1(h.x), z: r1(h.z) }, h.x, h.z, h.team); } return; }
    if (h.dirty) this.calc(h);
    if (blockedAt(h.x, h.z)) { const c = nearestFree(cellOf(h.x), cellOf(h.z)); if (c) { h.x = c[0] * CS - GO + 1; h.z = c[1] * CS - GO + 1; h.path = []; h.kb = null; } }
    h.hp = Math.min(h.maxhp, h.hp + h.hpr * dt); h.mp = Math.min(h.maxmp, h.mp + h.mpr * dt);
    if (h.pot > t) h.hp = Math.min(h.maxhp, h.hp + 120 / 6 * dt);
    this.regenBase(h, dt);
    for (const b of ['blue', 'red', 'dv']) if (h.buffs[b] && h.buffs[b] <= t) { delete h.buffs[b]; h.dirty = true; }
    if (h.rc > 0) { h.rc -= dt; if (h.rc <= 0) { h.rc = 0; const f = FOUNT[h.team]; this.emit({ k: 'tp', id: h.id, x: r1(h.x), z: r1(h.z) }, h.x, h.z, h.team); h.x = f[0] + rnd(-3, 3); h.z = f[1] + rnd(-3, 3); h.path = []; h.chase = 0; this.emit({ k: 'tp', id: h.id, x: r1(h.x), z: r1(h.z) }, h.x, h.z, h.team); } }
    if (h.bot) this.botAI(h, dt);
    h.atkT = Math.max(0, h.atkT - dt);
    if (h.kb) { this.stepKb(h, dt); return; }
    if (h.stun > t || h.root > t) { return; }
    const ms = (h.ms0 + (h.haste[1] > t ? h.ms0 * h.haste[0] / 100 : 0)) * (h.slow[1] > t ? 1 - h.slow[0] / 100 : 1) * 1;
    if (h.dash) {
      const d = h.dash, st = Math.min(d.left, d.spd * dt); const ok = stepMove(h, d.dx, d.dz, st); d.left -= st;
      if (d.w && d.dmg) for (const e of this.foes(h.team)) if (!d.hit.has(e.id) && !e.kind && hyp(e.x - h.x, e.z - h.z) < d.w + (e.rad || .8)) { d.hit.add(e.id); this.hitEffects(h, e, d.ab, d.dmg); }
      if (d.left <= .01 || !ok) h.dash = null; return;
    }
    if (h.dir && this.clk - h.dirT < .8 && (h.dir[0] || h.dir[1])) {
      const l = hyp(h.dir[0], h.dir[1]) || 1, dx = h.dir[0] / l, dz = h.dir[1] / l; h.rc = 0; h.f = Math.atan2(dz, dx); h.chase = 0; h.path = []; stepMove(h, dx, dz, ms * dt); return;
    }
    if (h.chase) {
      const e = this.byId(h.chase); if (!e || e.dead || e.alive === false || e.hp <= 0 || (e.kind && !this.targetable(e)) || (e.team === h.team && e.team != null) || (e.cls === 'h' && !this.seen(h.team, e.x, e.z, e))) { h.chase = 0; }
      else {
        const rng = CH[h.ch].rng + (e.kind ? e.r : (e.rad || .8)), d = hyp(e.x - h.x, e.z - h.z); h.f = Math.atan2(e.z - h.z, e.x - h.x);
        if (d <= rng) { h.path = []; if (h.atkT <= 0) this.basicAttack(h, e); }
        else { h.rc = 0; if (!h.path.length || t - (h.pathT || 0) > .4) { h.path = findPath(h.x, h.z, e.x, e.z); h.pathT = t; } this.follow(h, ms, dt); }
        return;
      }
    }
    if (h.path.length) { h.rc = 0; this.follow(h, ms, dt); }
  }
  follow(h, ms, dt) {
    let left = ms * dt; while (left > 0 && h.path.length) {
      const [px, pz] = h.path[0], d = hyp(px - h.x, pz - h.z);
      if (d < .15) { h.path.shift(); continue; } const s = Math.min(d, left); h.f = Math.atan2(pz - h.z, px - h.x); if (!stepMove(h, (px - h.x) / d, (pz - h.z) / d, s)) { h.path = []; break; } left -= s; if (s >= d - .01) h.path.shift();
    }
  }
  basicAttack(h, e) {
    const c = CH[h.ch]; h.atkT = c.ai; h.rc = 0; const dmg = h.ad + h.ap * .1 + (h.haste[1] > this.t && h.ch === 2 ? h.ad * .25 : 0);
    const d = hyp(e.x - h.x, e.z - h.z), delay = c.ps ? d / c.ps : .12;
    this.emit({ k: 'at', a: h.id, b: e.id, ps: c.ps, c: h.ch, x: r1(h.x), z: r1(h.z) }, h.x, h.z, h.team);
    this.q.push({ t: this.t + delay, fn: () => { if (!e.dead && e.hp > 0 && e.alive !== false) { const dd = this.dealDmg(h, e, dmg, 'p'); if (dd > 0 && h.fx && h.fx.lvamp) this.heal(h, dd * h.fx.lvamp); } } });
  }
  tickProj(dt) {
    for (let i = this.q.length - 1; i >= 0; i--) if (this.q[i].t <= this.t) { const f = this.q.splice(i, 1)[0]; f.fn(); }
    for (let i = this.pj.length - 1; i >= 0; i--) {
      const p = this.pj[i]; if (p.wait > 0) { p.wait -= dt; if (p.wait > 0) continue; if (p.ab.beam) { p.beam = 1; p.life = .9; } }
      if (p.beam) { const ex = p.x + p.dx * p.ab.rng, ez = p.z + p.dz * p.ab.rng; for (const e of this.foes(p.team)) { if (p.hit.has(e.id)) continue; const rad = e.kind ? (e.r || 2) : (e.rad || .8); if (distSeg(e.x, e.z, p.x, p.z, ex, ez) < p.w + rad + .6) { p.hit.add(e.id); this.hitEffects(p.o, e, p.ab, p.dmg, { ox: p.ox, oz: p.oz }); this.emit({ k: 'ph', x: r1(e.x), z: r1(e.z), c: p.col, big: 1 }, e.x, e.z); } } if (!p.eb && p.ab.endBurst) { p.eb = 1; for (const e of this.foes(p.team)) if (!e.kind && !p.hit.has(e.id) && hyp(e.x - ex, e.z - ez) < p.ab.endBurst + (e.rad || .8)) this.hitEffects(p.o, e, Object.assign({}, p.ab, { slow: null }), p.dmg * .5, { ox: ex, oz: ez }); this.emit({ k: 'ph', x: r1(ex), z: r1(ez), c: p.col, big: 1, r: p.ab.endBurst }, ex, ez); }
        p.life -= dt; if (p.life <= 0) this.pj.splice(i, 1); continue; }
      const st = Math.min(p.left, p.spd * dt), nx = p.x + p.dx * st, nz = p.z + p.dz * st; let hit = null, hitT = 1e9; const torn = !!p.ab.torn, thru = [];
      // Projectiles ignore walls and towers/nexus entirely. They stop on the first enemy (champion, minion, jungle monster) along their path.
      for (const e of this.foes(p.team)) {
        if (e.kind || p.hit.has(e.id)) continue;
        if (distSeg(e.x, e.z, p.x, p.z, nx, nz) >= p.w + (e.rad || .8)) continue;
        if (torn && e.cls !== 'h') { if (e.cls === 'm') thru.push(e); continue; }   // tornado: rolls through minions (damaging them) and monsters
        const tt = (e.x - p.x) * p.dx + (e.z - p.z) * p.dz;                          // nearest along the path wins
        if (tt < hitT) { hitT = tt; hit = e; }
      }
      for (const e of thru) { p.hit.add(e.id); this.hitEffects(p.o, e, Object.assign({}, p.ab, { torn: 0 }), p.dmg, { ox: p.ox, oz: p.oz }); this.emit({ k: 'ph', x: r1(e.x), z: r1(e.z), c: p.col, big: 0 }, e.x, e.z); }
      p.x = nx; p.z = nz; p.left -= st;
      if (hit) {
        p.hit.add(hit.id);
        if (p.ab.torn) { this.reveal(hit, p.team); hit.stun = Math.max(hit.stun || 0, this.t + 2); hit.air = this.t + 2; hit.path = []; hit.dash = null; this.emit({ k: 'twl', id: hit.id, x: r1(hit.x), z: r1(hit.z) }, hit.x, hit.z);
          if (p.ab.aoe) { for (const e of this.foes(p.team)) if (!e.kind && e !== hit && hyp(e.x - hit.x, e.z - hit.z) < p.ab.aoe + (e.rad || .8)) { this.dealDmg(p.o, e, p.dmg * .5, 'm'); if (e.cls === 'h') e.stun = Math.max(e.stun || 0, this.t + .8); } this.emit({ k: 'ph', x: r1(hit.x), z: r1(hit.z), c: p.col, big: 1, r: p.ab.aoe }, hit.x, hit.z); }
          this.pj.splice(i, 1); continue; }
        this.hitEffects(p.o, hit, p.ab, p.dmg, { ox: p.ox, oz: p.oz });
        if (p.ab.splash) for (const e of this.foes(p.team)) if (!e.kind && e !== hit && hyp(e.x - hit.x, e.z - hit.z) < p.ab.splash + (e.rad || .8)) this.hitEffects(p.o, e, Object.assign({}, p.ab, { slow: p.ab.splashSlow ? p.ab.slow : null, stun: null, kb: p.ab.splashKb ? p.ab.kb : 0 }), p.dmg * .65, { ox: hit.x, oz: hit.z });
        this.emit({ k: 'ph', x: r1(hit.x), z: r1(hit.z), c: p.col, big: p.ab.splash ? 1 : 0, r: p.ab.splash || 0 }, hit.x, hit.z);
        if (!p.ab.pierce) { this.pj.splice(i, 1); continue; }
      }
      if (p.left <= .01) this.pj.splice(i, 1);
    }
  }
  tickTraps(dt) {
    const t = this.t;
    for (let i = this.traps.length - 1; i >= 0; i--) {
      const tr = this.traps[i]; if (t > tr.until) { this.traps.splice(i, 1); continue; } if (t < tr.arm) continue;
      const vic = this.foes(tr.team).filter(e => !e.kind && hyp(e.x - tr.x, e.z - tr.z) < tr.r + (e.rad || .8) - .4);
      if (vic.length) { this.traps.splice(i, 1); this.emit({ k: 'trg', x: r1(tr.x), z: r1(tr.z), r: tr.r, c: tr.ab.col }, tr.x, tr.z); this.emit({ k: 'trg', x: r1(tr.x), z: r1(tr.z), r: tr.r, c: tr.ab.col }, null, null, tr.team); for (const e of vic) this.hitEffects(tr.o, e, tr.ab, tr.dmg, { ox: tr.x, oz: tr.z }); }
    }
    for (let i = this.bhs.length - 1; i >= 0; i--) {
      const b = this.bhs[i]; if (t > b.until) { this.bhs.splice(i, 1); continue; } if (t > b.t0 + b.life) continue;
      b.acc += dt;
      for (const e of this.foes(b.team)) { if (e.kind) continue; const d = hyp(e.x - b.x, e.z - b.z); if (d > b.r + (e.rad || .8) * .5) continue;
        if (e.dash) continue; const pull = 12.5 * (.9 + .6 * (1 - d / b.r)) * dt; if (d > .6) stepMove(e, (b.x - e.x) / d, (b.z - e.z) / d, Math.min(pull, d)); }
      if (b.acc >= .5) { b.acc -= .5; for (const e of this.foes(b.team)) { if (e.kind) continue; const d = hyp(e.x - b.x, e.z - b.z); if (d > b.r) continue; const dps = (d < b.core ? b.cD : b.eD) + (e.cls === 'h' ? (e.maxhp || 0) * (d < b.core ? b.pC : b.pE) : 0); this.dealDmg(b.o, e, dps * .5, 'm'); } }
    }
    for (const u of this.allUnits()) if (u.bn) {
      if (u.bn[1] <= t || u.hp <= 0) { u.bn = null; continue; } u.bn[3] += dt;
      if (u.bn[3] >= 1) { u.bn[3] -= 1; const src = u.bn[2]; this.dealDmg(src, u, u.bn[0], 'm', { noref: 1 }); }
    }
  }
  tickMinion(m, dt) {
    if (m.kb) { this.stepKb(m, dt); return; }
    if (m.stun > this.t || m.root > this.t) return; m.atkT = Math.max(0, m.atkT - dt);
    let tg = m.tg ? this.byId(m.tg) : null; if (tg && (tg.dead || tg.alive === false || tg.hp <= 0 || hyp(tg.x - m.x, tg.z - m.z) > 14 || (tg.kind && !this.targetable(tg)))) tg = null;
    if (!tg || this.tk % 10 === m.id % 10) {
      let best = null, bd = 1e9; const rg = m.range + 6;
      for (const e of this.minions) if (e.team !== m.team) { const d = hyp(e.x - m.x, e.z - m.z); if (d < rg && d < bd) { best = e; bd = d; } }
      if (!best) { for (const e of this.heroes) if (e.team !== m.team && !e.dead && this.seen(m.team, e.x, e.z, e)) { const d = hyp(e.x - m.x, e.z - m.z); if (d < m.range + 3 && d < bd) { best = e; bd = d; } } }
      if (!best) { for (const e of this.blds) if (e.team !== m.team && e.alive && this.targetable(e)) { const d = hyp(e.x - m.x, e.z - m.z) - e.r; if (d < m.range + 2 && d < bd) { best = e; bd = d; } } }
      if (best) tg = best;
    }
    m.tg = tg ? tg.id : 0;
    if (tg) {
      const d = hyp(tg.x - m.x, tg.z - m.z) - (tg.kind ? tg.r : (tg.rad || .9)); m.f = Math.atan2(tg.z - m.z, tg.x - m.x);
      if (d <= m.range) { if (m.atkT <= 0) { m.atkT = 1.1; const dm = m.dmg + (m.dv > this.t ? DV.buffDmg : 0), tgt = tg; this.emit({ k: 'at', a: m.id, b: tg.id, ps: m.kd === 1 || m.kd === 2 ? 22 : 0, c: -1 - m.kd, x: r1(m.x), z: r1(m.z), m: 1 }, m.x, m.z, m.team); this.q.push({ t: this.t + (m.kd === 1 || m.kd === 2 ? d / 22 : .2), fn: () => { if (tgt.hp > 0 && !tgt.dead && tgt.alive !== false) this.dealDmg(m, tgt, dm, 'p'); } }); } return; }
      stepMove(m, (tg.x - m.x) / (d + 1), (tg.z - m.z) / (d + 1), m.spd * dt); return;
    }
    const wp = m.path[m.wp];
    if (!wp) { const nx = NEX[1 - m.team]; const d = hyp(nx[0] - m.x, nx[1] - m.z); if (d > 6) stepMove(m, (nx[0] - m.x) / d, (nx[1] - m.z) / d, m.spd * dt); return; }
    const d = hyp(wp[0] - m.x, wp[1] - m.z); if (d < 2.5) { m.wp++; return; }
    m.f = Math.atan2(wp[1] - m.z, wp[0] - m.x); stepMove(m, (wp[0] - m.x) / d, (wp[1] - m.z) / d, m.spd * dt);
  }
  tickMon(m, dt) {
    if (m.kb) { this.stepKb(m, dt); return; }
    if (m.stun > this.t || m.root > this.t) return; m.atkT = Math.max(0, m.atkT - dt);
    let tg = m.tg ? this.byId(m.tg) : null;
    if (tg && (tg.dead || tg.hp <= 0 || hyp(tg.x - m.hx, tg.z - m.hz) > 24)) { tg = null; m.tg = 0; m.back = true; }
    if (!tg && !m.back) {
      for (const h of this.heroes) if (!h.dead && hyp(h.x - m.x, h.z - m.z) < (m.hit ? 14 : 5.5)) { tg = h; m.tg = h.id; for (const o of m.camp.mons) if (!o.tg) o.tg = h.id; break; }
    }
    if (m.hit && this.t - m.hit > 6) m.hit = 0;
    if (m.back) { const d = hyp(m.hx - m.x, m.hz - m.z); m.hp = Math.min(m.maxhp, m.hp + m.maxhp * .2 * dt); if (d < .5) { m.back = false; } else stepMove(m, (m.hx - m.x) / d, (m.hz - m.z) / d, m.spd * 1.6 * dt); return; }
    if (!tg) return;
    const d = hyp(tg.x - m.x, tg.z - m.z); m.f = Math.atan2(tg.z - m.z, tg.x - m.x);
    if (d <= m.range + m.rad * .5) { if (m.atkT <= 0) { m.atkT = m.rate; const tgt = tg; this.emit({ k: 'at', a: m.id, b: tg.id, ps: 0, c: -9, x: r1(m.x), z: r1(m.z), m: 1 }, m.x, m.z); this.q.push({ t: this.t + .25, fn: () => { if (tgt.hp > 0 && !tgt.dead) this.dealDmg(m, tgt, m.dmg * (1 + this.t / 1500), 'p'); } }); } return; }
    stepMove(m, (tg.x - m.x) / d, (tg.z - m.z) / d, m.spd * dt);
  }
  tickTurret(b, dt) {
    b.atkT = Math.max(0, b.atkT - dt); let tg = b.tg ? this.byId(b.tg) : null;
    if (tg && (tg.dead || tg.hp <= 0 || hyp(tg.x - b.x, tg.z - b.z) > b.range + 1 || (tg.cls === 'h' && !this.seen(b.team, tg.x, tg.z, tg)))) { tg = null; b.stk = 0; }
    if (!tg || this.tk % 8 === 0) {
      let best = null, bd = 1e9; for (const e of this.minions) if (e.team !== b.team) { const d = hyp(e.x - b.x, e.z - b.z); if (d < b.range && d < bd) { best = e; bd = d; } }

          if (!best) for (const e of this.heroes) if (e.team !== b.team && !e.dead && this.seen(b.team, e.x, e.z, e)) { const d = hyp(e.x - b.x, e.z - b.z); if (d < b.range && d < bd) { best = e; bd = d; } }
      if (best && best !== tg) { tg = best; b.stk = 0; }
    }
    b.tg = tg ? tg.id : 0;
    if (tg && b.atkT <= 0) {
      b.atkT = 1.15; b.stk = Math.min(3, b.stk + 1); const dm = b.dmg * (tg.cls === 'h' ? 1 + .3 * (b.stk - 1) : tg.cls === 'm' ? (tg.kd === 2 ? .6 : 1.4) : 1) * (1 + this.t / 2400), tgt = tg;
      this.emit({ k: 'tat', a: b.id, b: tg.id, s: b.stk, tm: b.team, x: r1(b.x), z: r1(b.z), tx: r1(tg.x), tz: r1(tg.z) }, b.x, b.z, b.team);
      this.q.push({ t: this.t + hyp(tg.x - b.x, tg.z - b.z) / 40, fn: () => { if (tgt.hp > 0 && !tgt.dead && b.alive) this.dealDmg(b, tgt, dm, 'p'); } });
    }
  }
  // ---------- bots ----------
  botAI(h, dt) {
    const t = this.t; h.aiT = (h.aiT || 0) - dt; if (h.aiT > 0) return; h.aiT = .25;
    const f = FOUNT[h.team], inB = hyp(h.x - f[0], h.z - f[1]) < FR + 6;
    h.dir = null;
    if (inB) { let guard = 0; while (guard++ < 3 && h.items.length < 6 && h.items.filter(i => i != null).length < BOT_BUILD.length) { const id = BOT_BUILD[h.items.length]; if (id == null || h.gold < ITEMS[id][2]) break; h.gold -= ITEMS[id][2]; h.items.push(id); h.dirty = true; } }
    const low = h.hp < h.maxhp * .32, path = LANES[h.lane].slice(); if (h.team) path.reverse();
    if (low || (h.mp < 30 && h.hp < h.maxhp * .6)) { h.chase = 0; if (!inB && (!h.path.length || t - (h.pathT || 0) > 2)) { h.path = findPath(h.x, h.z, f[0], f[1]); h.pathT = t; } if (inB && h.hp >= h.maxhp * .9) { h.botBack = 0; } if (!inB) return; if (h.hp < h.maxhp * .9) return; }
    // pick a fight
    let target = null, td = 1e9; const rng = CH[h.ch].rng;
    for (const e of this.foes(h.team)) { if (e.kind && e.kind !== 't') continue; const d = hyp(e.x - h.x, e.z - h.z); const w = d - (e.cls === 'h' ? 4 : 0); if (d < rng + 4 && w < td && (e.kind !== 't' || this.minions.some(m => m.team === h.team && hyp(m.x - e.x, m.z - e.z) < 14))) { target = e; td = w; } }
    for (const e of this.heroes) if (e.team !== h.team && !e.dead && hyp(e.x - h.x, e.z - h.z) < 28 && this.seen(h.team, e.x, e.z, e)) {
      const d = hyp(e.x - h.x, e.z - h.z);
      if (h.hp < h.maxhp * .5 && d < 16 && h.cd[7] <= t && h.mp >= 55) this.cast(h, 7, e.x, e.z, e.id);
      else for (const i of [9, 4, 0, 1, 2, 5, 10, 8, 3, 11]) { const ab = SPELLS[i]; if (h.lvl < (ab.lv || 1) || h.cd[i] > t || h.mp < ab.mp || d > ab.rng - 1) continue; this.cast(h, i, e.x, e.z, e.id); break; }
      if (!target || e.cls === 'h') { target = e; }
    }
    if (target && !(target.kind && !this.targetable(target))) { h.chase = target.id; return; }
    h.chase = 0;
    // advance behind the allied wave
    let tx = null, tz = null, best = -1;
    for (const m of this.minions) if (m.team === h.team && m.ln === h.lane) { const idx = m.wp; if (idx > best) { best = idx; tx = m.x; tz = m.z; } }
    if (tx === null) { const tur = this.blds.filter(b => b.team === h.team && b.kind === 't' && b.alive && b.lane === h.lane).sort((a, b) => hyp(a.x - f[0], a.z - f[1]) - hyp(b.x - f[0], b.z - f[1])).pop(); if (tur) { tx = tur.x - (h.team ? -3 : 3); tz = tur.z - (h.team ? -3 : 3); } else { tx = path[2][0]; tz = path[2][1]; } }
    if (hyp(tx - h.x, tz - h.z) > 4 && (!h.path.length || t - (h.pathT || 0) > 1.2)) { h.path = findPath(h.x, h.z, tx + rnd(-3, 3), tz + rnd(-3, 3)); h.pathT = t; }
    if (t > 240 && this.t % 60 < 1 && (h.team ? this.blds.find(b => b.team === 0 && b.kind === 't' && b.alive) : this.blds.find(b => b.team === 1 && b.kind === 't' && b.alive))) { /* late game: push along lane */ }
  }
  // ---------- inbound ----------
  onMsg(p, m) {
    const h = p.hero; if (!h || this.phase === 'end') return; const now = this.t;
    switch (m.t) {
      case 'mv': if (this.clk - (h.mvT || 0) < .04) break; h.mvT = this.clk; if (!h.dead && h.stun <= now && !h.dash) { h.chase = 0; h.dir = null; h.rc = 0; h.path = findPath(h.x, h.z, clamp(+m.x || 0, -145, 145), clamp(+m.z || 0, -145, 145)); } break;
      case 'dir': { const dx = clamp(Number.isFinite(+m.x) ? +m.x : 0, -1, 1), dz = clamp(Number.isFinite(+m.z) ? +m.z : 0, -1, 1); h.dirT = this.clk; if (hyp(dx, dz) < .06) h.dir = null; else { h.dir = [dx, dz]; h.path = []; h.chase = 0; h.rc = 0; } break; }
      case 'atk': if (!h.dead) { let tg = m.id ? this.byId(m.id | 0) : null; if (!tg) { let bd = 1e9; const rng = CH[h.ch].rng + 2.5; for (const e of this.foes(h.team)) { if (e.kind && !this.targetable(e)) continue; if (e.cls === 'h' && !this.seen(h.team, e.x, e.z, e)) continue; const d = hyp(e.x - h.x, e.z - h.z) - (e.kind ? e.r : 0); const w = d - (e.cls === 'h' ? 3 : 0); if (d < rng && w < bd) { tg = e; bd = w; } } } if (tg && tg.team !== h.team) { h.chase = tg.id; h.dir = null; h.path = []; } } break;
      case 'sk': h.skin = (m.sk | 0) % 3; this.cast(h, m.i | 0, +m.x || h.x, +m.z || h.z, m.id | 0); break;
      case 'rc': if (!h.dead && !h.rc && h.stun <= now) { h.rc = 10; h.path = []; h.chase = 0; h.dir = null; this.emit({ k: 'rcs', id: h.id, x: r1(h.x), z: r1(h.z) }, h.x, h.z, h.team); } break;
      case 'buy': { const it = m.it | 0, d = ITEMS[it]; if (!d || h.dead && false) break; const f = FOUNT[h.team]; if (!(h.dead || hyp(h.x - f[0], h.z - f[1]) < FR + 10)) { this.to(p, { t: 'ev', k: 'msg', s: 'You can only shop at your base (or while dead).' }); break; }
        if (h.gold < d[2]) { this.to(p, { t: 'ev', k: 'msg', s: 'Not enough gold.' }); break; } if (it === 0) { h.gold -= d[2]; h.pot = (h.pot > now ? h.pot : now) + 6; h.hp = Math.min(h.maxhp, h.hp + 0); break; }
        const slot = h.items.findIndex(x => x == null); if (h.items.length >= 6 && slot < 0) { this.to(p, { t: 'ev', k: 'msg', s: 'Inventory full.' }); break; }
        if (d[4] === 'boots' && h.items.some(x => x != null && ITEMS[x][4] === 'boots')) { this.to(p, { t: 'ev', k: 'msg', s: 'You already own boots.' }); break; }
        h.gold -= d[2]; if (slot >= 0) h.items[slot] = it; else h.items.push(it); h.dirty = true; break; }
      case 'sell': { const s = m.s | 0, it = h.items[s]; const f = FOUNT[h.team]; if (it == null || !(h.dead || hyp(h.x - f[0], h.z - f[1]) < FR + 10)) break; h.gold += Math.floor(ITEMS[it][2] * .7); h.items[s] = null; h.dirty = true; break; }
    }
  }
  // ---------- outbound ----------
  hv(h) { return [h.id, h.team, h.ch, r1(h.x), r1(h.z), Math.round(h.hp), h.maxhp, h.lvl, (h.dead ? 1 : 0) | (h.rc > 0 ? 2 : 0) | (h.stun > this.t ? 4 : 0) | (h.slow[1] > this.t ? 8 : 0) | (h.hz ? 16 : 0) | (h.sh[1] > this.t && h.sh[0] > 0 ? 32 : 0) | (h.haste[1] > this.t ? 64 : 0) | (h.dash ? 128 : 0) | (h.air > this.t ? 256 : 0) | (h.root > this.t ? 512 : 0), r1(h.f), h.mp ? Math.round(h.mp) : 0, h.maxmp]; }
  snapshot() {
    if (this.phase !== 'play') this.prepVision(); const out = [];
    for (const team of [0, 1]) {
      const H = [], M = [], J = [], P = [];
      for (const h of this.heroes) if (h.team === team || (!h.dead && this.seen(team, h.x, h.z, h))) H.push(this.hv(h));
      for (const m of this.minions) if (m.team === team || this.seen(team, m.x, m.z, m)) M.push([m.id, m.kd, m.team, r1(m.x), r1(m.z), Math.round(m.hp), Math.round(m.maxhp), r1(m.f)]);
      for (const m of this.mons) if (this.seen(team, m.x, m.z)) J.push([m.id, m.type, r1(m.x), r1(m.z), Math.round(m.hp), Math.round(m.maxhp), r1(m.f), m.tg ? 1 : 0]);
      for (const p of this.pj) if (!(p.wait > 0) && !p.beam && (p.team === team || this.seen(team, p.x, p.z))) P.push([p.id, p.c, p.i, r1(p.x), r1(p.z), r1(p.dx), r1(p.dz), p.team]);
      const TR = this.traps.filter(x => x.team === team).map(x => [x.id, r1(x.x), r1(x.z), x.r, this.t >= x.arm ? 1 : 0]);
      const BH = this.bhs.filter(x => x.team === team || this.seen(team, x.x, x.z)).map(x => [x.id, r1(x.x), r1(x.z), x.r, x.core, r1(Math.max(0, x.t0 + x.life - this.t)), x.team, r1(this.t - x.t0)]);
      const DW = this.dws.filter(w => !(w.delay > 0)).map(w => [w.kind, w.team, r1(w.x), r1(w.z), r1(w.r)]);
      const DG = this.dvs.filter(d => d.team === team || this.seen(team, d.x, d.z)).map(d => [d.id, d.team, r1(d.x), r1(d.z), d.n, r1(this.t - d.t0)]);
      out.push({ H, M, J, P, TR, BH, DW, DG });
    }
    return out;
  }
  broadcast() {
    if (!this.players.size) return;
    const snaps = this.snapshot(), bl = this.t % 1 < .1 ? this.blds.map(b => [b.id, Math.round(b.hp), b.alive ? 1 : 0]) : null;
    const zn = this.zn.length ? this.zn.map(z => [z.id, r1(z.x), r1(z.z), z.r, r1(z.t), z.team, SPELLS.indexOf(z.ab)]) : null;
    for (const p of this.players.values()) {
      const h = p.hero; if (!h) continue; const s = snaps[h.team];
      const me = { hp: Math.round(h.hp), mhp: h.maxhp, mp: Math.round(h.mp), mmp: h.maxmp, g: Math.round(h.gold), xp: Math.round(h.xp), xn: need(h.lvl), l: h.lvl, cd: h.cd.map(c => Math.max(0, r1(c - this.t))), it: h.items.slice(), x: r1(h.x), z: r1(h.z), rt: h.dead ? r1(h.respT) : 0, rc: r1(h.rc), ap: h.ap, ad: Math.round(h.ad), ar: Math.round(h.ar), mr: Math.round(h.mr), ms: r1(h.ms0), cdr: Math.round(h.cdr * 100), k: h.k, d: h.d, a: h.a, cs: h.cs, pot: h.pot > this.t ? 1 : 0, bf: Object.entries(h.buffs).filter(e => e[1] > this.t).map(e => [e[0], Math.round(e[1] - this.t)]), dr: this.drag[h.team], dd: this.drag[1 - h.team], hd: this.hideState(h) };
      const o = { t: 's', T: r1(this.t), ph: this.phase, pre: r1(this.pre), h: s.H, m: s.M, j: s.J, p: s.P, me, ev: this.msg[h.team].length ? this.msg[h.team] : undefined, bd: bl || undefined, zn: zn || undefined, tr: s.TR.length ? s.TR : undefined, bh: s.BH.length ? s.BH : undefined, dw: s.DW.length ? s.DW : undefined, dg: s.DG.length ? s.DG : undefined, kl: this.kills };
      this.to(p, o);
    }
    this.msg[0] = []; this.msg[1] = [];
    this.bc = (this.bc || 0) + 1; if (this.bc % 20 === 0) this.sendScore(false);
  }
  sendScore(final) {
    const rows = this.heroes.map(h => [h.id, h.name, h.team, h.ch, h.lvl, h.k, h.d, h.a, h.cs, h.items.slice(), Math.round(h.gold)]);
    for (const p of this.players.values()) this.to(p, { t: 'ro', rows, final: final === false ? 0 : this.phase === 'end' ? 1 : 0, w: this.winner, T: r1(this.t) });
  }
}

// ============================================================ server
const games = new Map(); let gid = 1, pid = 1;
const assign = () => { for (const g of games.values()) if (g.heroes.filter(h => h.p).length < MAXH) return g; const g = new Game(gid++); games.set(g.id, g); console.log('Created rift game', g.id); return g; };
const findSid = sid => { if (!sid) return null; for (const g of games.values()) for (const p of g.players.values()) if (p.sid === sid) return { g, p }; return null; };
const server = http.createServer((q, r) => { r.writeHead(200, { 'content-type': 'text/plain' }); let pl = 0; for (const g of games.values()) pl += g.players.size; r.end('Rift Arena server running. Games: ' + games.size + ' players: ' + pl); });
const wss = new WebSocketServer({ server, maxPayload: 1024 });
wss.on('connection', (ws, req) => {
  let q; try { q = new URL(req.url, 'http://x').searchParams; } catch { q = new URLSearchParams(); }
  const sid = /^[\w-]{8,40}$/.test(q.get('sid') || '') ? q.get('sid') : null;
  ws.isAlive = true; ws.tok = 120; ws.lt = Date.now(); ws.on('pong', () => { ws.isAlive = true; });
  let game, p;
  const ex = findSid(sid);
  const hello = (resumed) => ws.send(JSON.stringify({ t: 'hi', id: p.hero.id, team: p.hero.team, ch: p.hero.ch, room: game.id, resumed, map: MAP_MSG, blds: game.blds.map(b => [b.id, b.kind, b.team, b.lane, b.tier, b.x, b.z, b.maxhp, b.r]), T: r1(game.t), ph: game.phase }));
  ws.send(DEFS_MSG.replace('{', '{"t":"defs",'));
  if (ex) { game = ex.g; p = ex.p; clearTimeout(p.leaveT); const old = p.ws; p.ws = ws; if (old && old !== ws) { old.replaced = true; try { old.terminate(); } catch {} } hello(true); }
  ws.on('message', d => {
    const now = Date.now(); ws.tok = Math.min(120, ws.tok + (now - ws.lt) / 1000 * 80); ws.lt = now; if (ws.tok < 1) return; ws.tok--; ws.isAlive = true;
    let m; try { m = JSON.parse(d); } catch { return; } if (!m || typeof m !== 'object') return;
    if (m.t === 'pg') { try { ws.send(JSON.stringify({ t: 'pg', c: m.c })); } catch (e) {} return; }
    if (p && p.ws !== ws) return;
    if (m.t === 'j' && !p) {
      game = assign(); p = { id: pid++, sid, ws, hero: null }; const name = String(m.n || 'Player').replace(/[<>&]/g, '').slice(0, 16) || 'Player';
      const h = game.addHuman(p, name, clamp(m.c | 0, 0, CH.length - 1)); if (!h) { ws.send(JSON.stringify({ t: 'full' })); p = null; return; }
      game.players.set(p.id, p); hello(false); game.sendScore(false); return;
    }
    if (p && p.hero) try { game.onMsg(p, m); } catch (e) { console.error('msg', e); }
  });
  ws.on('close', () => { if (!p || p.ws !== ws) return; p.ws = null; p.leaveT = setTimeout(() => { if (game.players.get(p.id) === p) game.dropHuman(p); }, GRACE); });
  ws.on('error', () => {});
});
setInterval(() => { for (const ws of wss.clients) { if (!ws.isAlive) { ws.terminate(); continue; } ws.isAlive = false; try { ws.ping(); } catch {} } }, 8000);
let tk = 0, lastLoop = Date.now(), acc = 0;
// FIX: setInterval(50) fires late when the host CPU is shared (free tiers), and every late tick made the whole game run slower than
// real time (rubber-banding). Run a fixed 20 Hz step but catch up on missed steps (max 4 per wake-up).
setInterval(() => {
  const now = Date.now(); acc = Math.min(acc + (now - lastLoop), 400); lastLoop = now;
  let steps = 0;
  while (acc >= DT * 1000 - 1 && steps++ < 4) {
    acc -= DT * 1000; tk++;
    for (const g of games.values()) {
      try { g.tick(DT * SPEED); if ((tk & 1) === 0 && (acc < DT * 1000 - 1 || steps >= 4)) g.broadcast(); } catch (e) { console.error('tick error', e); }
      if (!g.players.size) { g.idle += DT; if (g.idle > 30) { games.delete(g.id); console.log('Closed rift game', g.id); } } else g.idle = 0;
    }
  }
}, 25);
server.listen(process.env.PORT || 3100, () => console.log('Rift Arena server on port', process.env.PORT || 3100));
                                                                                                                                                                                
