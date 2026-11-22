// Maren's cards. Each one: type (attack, skill, charm, or status/curse for the unplayable ones),
// rarity, cost in Flame, what it targets, its values `v` and upgraded values `u` (upgraded cost `uc`),
// its text, and `play(x, v)` with the actions of engine/combat.js (x.dmg, x.ward, x.apply, …).
// In the text, f.d() and f.w() show damage and Ward as they would land right now (Blaze, Dimmed,
// Tallow), so the numbers on a card are always the truth.
//   art: the motif of the card's picture (gfx/art.js)

const s = (n, one, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;

export const CARDS = {
  // ---- the starting deck ----
  flick: {
    name: 'Flick', type: 'attack', rarity: 'starter', cost: 1, target: 'enemy', art: 'spark',
    v: { d: 6 }, u: { d: 9 },
    text: (v, f) => `Deal ${f.d(v.d)} damage.`,
    play: (x, v) => x.dmg(v.d),
  },
  tallow_ward: {
    name: 'Tallow Ward', type: 'skill', rarity: 'starter', cost: 1, target: 'self', art: 'shield',
    v: { w: 5 }, u: { w: 8 },
    text: (v, f) => `Gain ${f.w(v.w)} Ward.`,
    play: (x, v) => x.ward(v.w),
  },
  strike_match: {
    name: 'Strike a Match', type: 'skill', rarity: 'starter', cost: 0, target: 'self', art: 'match',
    v: { e: 1 }, u: { e: 2 },
    text: (v) => `Gain ${s(v.e, 'Ember')}. Draw 1 card.`,
    play: (x, v) => { x.embers(v.e); x.draw(1); },
  },
  flare: {
    name: 'Flare', type: 'attack', rarity: 'starter', cost: 2, target: 'enemy', art: 'flame',
    v: { d: 8, s: 2 }, u: { d: 11, s: 3 },
    text: (v, f) => `Deal ${f.d(v.d)} damage. Apply ${v.s} Scorch.`,
    play: (x, v) => { x.dmg(v.d); x.apply('scorch', v.s); },
  },

  // ---- common ----
  sear: {
    name: 'Sear', type: 'attack', rarity: 'common', cost: 1, target: 'enemy', art: 'flame',
    v: { d: 4, s: 3 }, u: { d: 5, s: 5 },
    text: (v, f) => `Deal ${f.d(v.d)} damage. Apply ${v.s} Scorch.`,
    play: (x, v) => { x.dmg(v.d); x.apply('scorch', v.s); },
  },
  cinder_lash: {
    name: 'Cinder Lash', type: 'attack', rarity: 'common', cost: 1, target: 'enemy', art: 'lash',
    v: { d: 4 }, u: { d: 6 },
    text: (v, f) => `Deal ${f.d(v.d)} damage twice.`,
    play: (x, v) => x.dmg(v.d, { hits: 2 }),
  },
  wick_snap: {
    name: 'Wick Snap', type: 'attack', rarity: 'common', cost: 0, target: 'enemy', art: 'spark',
    v: { d: 3 }, u: { d: 5 },
    text: (v, f) => `Deal ${f.d(v.d)} damage. Gain 1 Ember.`,
    play: (x, v) => { x.dmg(v.d); x.embers(1); },
  },
  spark_spray: {
    name: 'Spark Spray', type: 'attack', rarity: 'common', cost: 1, target: 'all', art: 'spray',
    v: { d: 4 }, u: { d: 7 },
    text: (v, f) => `Deal ${f.d(v.d)} damage to ALL enemies.`,
    play: (x, v) => x.dmg(v.d, { all: true }),
  },
  brand: {
    name: 'Brand', type: 'attack', rarity: 'common', cost: 2, target: 'enemy', art: 'brand',
    v: { d: 12, b: 1 }, u: { d: 15, b: 2 },
    text: (v, f) => `Deal ${f.d(v.d)} damage. Apply ${v.b} Brittle.`,
    play: (x, v) => { x.dmg(v.d); x.apply('brittle', v.b); },
  },
  smother: {
    name: 'Smother', type: 'attack', rarity: 'common', cost: 1, target: 'enemy', art: 'smoke',
    v: { d: 7, m: 1 }, u: { d: 9, m: 2 },
    text: (v, f) => `Deal ${f.d(v.d)} damage. Apply ${v.m} Dimmed.`,
    play: (x, v) => { x.dmg(v.d); x.apply('dim', v.m); },
  },
  lamp_swing: {
    name: 'Lamp Swing', type: 'attack', rarity: 'common', cost: 1, target: 'enemy', art: 'lantern',
    v: { d: 7, x: 4 }, u: { d: 9, x: 6 },
    text: (v, f) => `Deal ${f.d(v.d)} damage. If you have Ward, deal ${v.x} more.`,
    play: (x, v) => x.dmg(v.d + (x.block > 0 ? v.x : 0)),
  },
  molten_coat: {
    name: 'Molten Coat', type: 'skill', rarity: 'common', cost: 2, target: 'self', art: 'shield',
    v: { w: 12 }, u: { w: 16 },
    text: (v, f) => `Gain ${f.w(v.w)} Ward.`,
    play: (x, v) => x.ward(v.w),
  },
  trim_wick: {
    name: 'Trim the Wick', type: 'skill', rarity: 'common', cost: 1, target: 'self', art: 'scissors',
    v: { n: 2 }, u: { n: 3 },
    text: (v) => `Draw ${v.n} cards.`,
    play: (x, v) => x.draw(v.n),
  },
  bellows: {
    name: 'Bellows', type: 'skill', rarity: 'common', cost: 1, target: 'self', art: 'bellows',
    v: { e: 3 }, u: { e: 4 },
    text: (v) => `Gain ${s(v.e, 'Ember')}.`,
    play: (x, v) => x.embers(v.e),
  },
  fume: {
    name: 'Fume', type: 'skill', rarity: 'common', cost: 1, target: 'enemy', art: 'smoke',
    v: { m: 2, w: 4 }, u: { m: 3, w: 6 },
    text: (v, f) => `Apply ${v.m} Dimmed. Gain ${f.w(v.w)} Ward.`,
    play: (x, v) => { x.apply('dim', v.m); x.ward(v.w); },
  },
  soot_screen: {
    name: 'Soot Screen', type: 'skill', rarity: 'common', cost: 1, target: 'self', art: 'smoke',
    v: { w: 5 }, u: { w: 8 },
    text: (v, f) => `Gain ${f.w(v.w)} Ward. Draw 1 card.`,
    play: (x, v) => { x.ward(v.w); x.draw(1); },
  },
  pour_tallow: {
    name: 'Pour Tallow', type: 'skill', rarity: 'common', cost: 0, target: 'self', art: 'drip',
    v: { w: 3 }, u: { w: 5 },
    text: (v, f) => `Gain ${f.w(v.w)} Ward. Retain.`, retain: true,
    play: (x, v) => x.ward(v.w),
  },

  // ---- uncommon ----
  lantern_sweep: {
    name: 'Lantern Sweep', type: 'attack', rarity: 'uncommon', cost: 2, target: 'all', art: 'lantern',
    v: { d: 9 }, u: { d: 12 },
    text: (v, f) => `Deal ${f.d(v.d)} damage to ALL enemies.`,
    play: (x, v) => x.dmg(v.d, { all: true }),
  },
  backdraft: {
    name: 'Backdraft', type: 'attack', rarity: 'uncommon', cost: 1, uc: 0, target: 'enemy', art: 'wave',
    v: {}, u: {},
    text: (v, f) => `Deal damage equal to your Ward${f.live ? ` (${f.d(f.block)})` : ''}.`,
    play: (x) => x.dmg(x.block),
  },
  stoke: {
    name: 'Stoke', type: 'skill', rarity: 'uncommon', cost: 1, target: 'enemy', art: 'flame',
    v: { burn: 1 }, u: { burn: 0 },
    text: (v) => `Double the enemy’s Scorch.${v.burn ? ' Burn.' : ''}`,
    burns: (v) => !!v.burn,
    play: (x) => x.apply('scorch', x.targetStatus('scorch')),
  },
  ember_toss: {
    name: 'Ember Toss', type: 'attack', rarity: 'uncommon', cost: 1, target: 'enemy', art: 'ember',
    v: { d: 4 }, u: { d: 6 },
    text: (v, f) => `Spend all Embers. Deal ${f.d(v.d)} damage for each${f.live ? ` (${f.embers})` : ''}.`,
    play: (x, v) => { const n = x.spendAll(); if (n) x.dmg(v.d, { hits: n }); },
  },
  wax_seal: {
    name: 'Wax Seal', type: 'skill', rarity: 'uncommon', cost: 1, target: 'self', art: 'seal',
    v: { w: 8 }, u: { w: 11 },
    text: (v, f) => `Gain ${f.w(v.w)} Ward. Your Ward is kept next turn.`,
    play: (x, v) => { x.ward(v.w); x.self('bank', 1); },
  },
  rekindle: {
    name: 'Rekindle', type: 'skill', rarity: 'uncommon', cost: 1, uc: 0, target: 'self', art: 'ember',
    v: {}, u: {},
    text: () => 'Spend 2 Embers: gain 2 Flame.',
    playable: (x) => x.embersNow >= 2,
    play: (x) => { if (x.spend(2)) x.flame(2); },
  },
  ashfall: {
    name: 'Ashfall', type: 'skill', rarity: 'uncommon', cost: 2, target: 'all', art: 'ash',
    v: { s: 4 }, u: { s: 6 },
    text: (v) => `Apply ${v.s} Scorch to ALL enemies.`,
    play: (x, v) => x.apply('scorch', v.s, 'all'),
  },
  melt: {
    name: 'Melt', type: 'attack', rarity: 'uncommon', cost: 1, target: 'enemy', art: 'drip',
    v: { d: 8 }, u: { d: 11 },
    text: (v, f) => `Remove the enemy’s Ward. Deal ${f.d(v.d)} damage.`,
    play: (x, v) => { x.stripWard(); x.dmg(v.d); },
  },
  moth_lure: {
    name: 'Moth Lure', type: 'skill', rarity: 'uncommon', cost: 1, target: 'enemy', art: 'moth',
    v: { b: 2 }, u: { b: 3 },
    text: (v) => `Apply ${v.b} Brittle. Draw 1 card.`,
    play: (x, v) => { x.apply('brittle', v.b); x.draw(1); },
  },
  quickwick: {
    name: 'Quickwick', type: 'skill', rarity: 'uncommon', cost: 0, target: 'self', art: 'scissors',
    v: { n: 2 }, u: { n: 3 },
    text: (v) => `Draw ${v.n} cards. Burn.`, burns: () => true,
    play: (x, v) => x.draw(v.n),
  },
  flash: {
    name: 'Flash', type: 'skill', rarity: 'uncommon', cost: 0, target: 'all', art: 'spark',
    v: { burn: 1 }, u: { burn: 0 },
    text: (v) => `Apply 1 Dimmed and 1 Brittle to ALL enemies.${v.burn ? ' Burn.' : ''}`,
    burns: (v) => !!v.burn,
    play: (x) => { x.apply('dim', 1, 'all'); x.apply('brittle', 1, 'all'); },
  },
  smoulder: {
    name: 'Smoulder', type: 'attack', rarity: 'uncommon', cost: 1, target: 'enemy', art: 'ash',
    v: { d: 6, e: 2 }, u: { d: 8, e: 3 },
    text: (v, f) => `Deal ${f.d(v.d)} damage. If the enemy has Scorch, gain ${s(v.e, 'Ember')}.`,
    play: (x, v) => { const lit = x.targetStatus('scorch') > 0; x.dmg(v.d); if (lit) x.embers(v.e); },
  },
  candle_vigil: {
    name: 'Candle Vigil', type: 'charm', rarity: 'uncommon', cost: 1, uc: 0, target: 'self', art: 'candle',
    v: {}, u: {},
    text: () => 'At the start of your turn, gain 1 Ember.',
    play: (x) => x.self('vigil', 1),
  },
  hearthsong: {
    name: 'Hearthsong', type: 'charm', rarity: 'uncommon', cost: 1, target: 'self', art: 'hearth',
    v: { w: 3 }, u: { w: 5 },
    text: (v) => `At the end of your turn, gain ${v.w} Ward.`,
    play: (x, v) => x.self('hearth', v.w),
  },
  tallow_skin: {
    name: 'Tallow Skin', type: 'charm', rarity: 'uncommon', cost: 1, target: 'self', art: 'drip',
    v: { t: 1 }, u: { t: 2 },
    text: (v) => `Gain ${v.t} Tallow.`,
    play: (x, v) => x.self('tallow', v.t),
  },
  blaze_up: {
    name: 'Blaze Up', type: 'charm', rarity: 'uncommon', cost: 1, target: 'self', art: 'flame',
    v: { k: 2 }, u: { k: 3 },
    text: (v) => `Gain ${v.k} Blaze.`,
    play: (x, v) => x.self('blaze', v.k),
  },

  // ---- rare ----
  inferno: {
    name: 'Inferno', type: 'attack', rarity: 'rare', cost: 3, target: 'all', art: 'inferno',
    v: { d: 18, s: 3 }, u: { d: 24, s: 4 },
    text: (v, f) => `Deal ${f.d(v.d)} damage and apply ${v.s} Scorch to ALL enemies. Burn.`, burns: () => true,
    play: (x, v) => { x.dmg(v.d, { all: true }); x.apply('scorch', v.s, 'all'); },
  },
  pyre_heart: {
    name: 'Pyre Heart', type: 'charm', rarity: 'rare', cost: 2, uc: 1, target: 'self', art: 'heart',
    v: {}, u: {},
    text: () => 'Your attacks apply 1 Scorch.',
    play: (x) => x.self('pyre', 1),
  },
  everflame: {
    name: 'Everflame', type: 'charm', rarity: 'rare', cost: 3, uc: 2, target: 'self', art: 'sun',
    v: {}, u: {},
    text: () => 'At the start of your turn, gain 1 Flame.',
    play: (x) => x.self('everflame', 1),
  },
  conflagrate: {
    name: 'Conflagrate', type: 'skill', rarity: 'rare', cost: 1, target: 'enemy', art: 'inferno',
    v: { s: 3 }, u: { s: 4 },
    text: (v, f) => `Spend all Embers. Apply ${v.s} Scorch for each${f.live ? ` (${f.embers * v.s})` : ''}.`,
    play: (x, v) => { const n = x.spendAll(); if (n) x.apply('scorch', n * v.s); },
  },
  glass_candle: {
    name: 'Glass Candle', type: 'skill', rarity: 'rare', cost: 0, target: 'self', art: 'candle',
    v: { h: 3 }, u: { h: 1 },
    text: (v) => `Lose ${v.h} HP. Gain 2 Flame.`,
    play: (x, v) => { x.loseHp(v.h); x.flame(2); },
  },
  wildfire: {
    name: 'Wildfire', type: 'attack', rarity: 'rare', cost: 2, target: 'all', art: 'spray',
    v: { d: 5, n: 4 }, u: { d: 5, n: 6 },
    text: (v, f) => `Deal ${f.d(v.d)} damage to a random enemy ${v.n} times.`,
    play: (x, v) => x.dmg(v.d, { hits: v.n, random: true }),
  },
  wax_fortress: {
    name: 'Wax Fortress', type: 'skill', rarity: 'rare', cost: 3, uc: 2, target: 'self', art: 'seal',
    v: { w: 28 }, u: { w: 30 },
    text: (v, f) => `Gain ${f.w(v.w)} Ward. Burn.`, burns: () => true,
    play: (x, v) => x.ward(v.w),
  },
  ashen_verse: {
    name: 'Ashen Verse', type: 'attack', rarity: 'rare', cost: 1, target: 'enemy', art: 'ash',
    v: { d: 6, x: 3 }, u: { d: 8, x: 4 },
    text: (v, f) => `Deal ${f.d(v.d)} damage, and ${v.x} more for each Burnt card${f.live ? ` (${f.burnt})` : ''}.`,
    play: (x, v) => x.dmg(v.d + v.x * x.burntCount),
  },

  // ---- not Maren's: the things the dark puts in her deck ----
  soot: {
    name: 'Soot', type: 'status', rarity: 'special', cost: null, target: 'self', art: 'smoke', unplayable: true,
    v: {}, u: {},
    text: () => 'Unplayable. If it’s in your hand at the end of your turn, lose 2 HP. Burn.',
  },
  dread: {
    name: 'Dread', type: 'curse', rarity: 'special', cost: null, target: 'self', art: 'void', unplayable: true,
    v: {}, u: {},
    text: () => 'Unplayable. A weight you carry down.',
  },
};

export const STARTER_DECK = [
  'flick', 'flick', 'flick', 'flick', 'flick', 'tallow_ward', 'tallow_ward', 'tallow_ward', 'tallow_ward', 'strike_match', 'flare',
];

export const byRarity = (rarity) => Object.keys(CARDS).filter((id) => CARDS[id].rarity === rarity);

/** The values, cost and flags of a card as it is (upgraded or not) */
export function cardStats(card) {
  const def = CARDS[card.id];
  const v = card.up ? { ...def.v, ...def.u } : def.v;
  const cost = card.up && def.uc !== undefined ? def.uc : def.cost;
  return { def, v, cost, burns: def.burns ? def.burns(v) : false };
}

export const cardName = (card) => CARDS[card.id].name + (card.up ? '+' : '');
export const canUpgrade = (card) => !card.up && !CARDS[card.id].unplayable;
