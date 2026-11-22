// What lives below Lowmere. Each foe: health range, picture (gfx/art.js), its moves, and `ai(e, k)`,
// which picks the next move (shown to the player as the intent before it happens).
// A move is plain data, read by engine/combat.js:
//   atk + hits   attack Maren          block      gain Ward
//   buff {…}     statuses on itself     buffAll    on every ally (itself too)
//   debuff {…}   statuses on Maren      add [card, n, pile]  put cards in her deck for the fight
//   heal n       summon [kind, n]       flee       leaves the fight
// k: { turn, rng, hist (its last moves), hpFrac, allies (others alive), pick([[move, weight]]) }.

// the move by turn, round and round
const rotate = (...moves) => (e, k) => moves[k.turn % moves.length];
// a weighted pick that never does the same thing three times in a row
const mix = (weights) => (e, k) => {
  const [a, b] = k.hist.slice(-2);
  const ok = weights.filter(([m]) => !(a === m && b === m));
  return k.pick(ok.length ? ok : weights);
};

export const ENEMIES = {
  // ---------- Act I: the Drowned Market ----------
  lampmoth: {
    name: 'Lampmoth', hp: [11, 15], art: 'moth', size: 's',
    moves: { flit: { name: 'Flit', atk: 5 }, dust: { name: 'Wing Dust', atk: 2, debuff: { dim: 1 } } },
    ai: mix([['flit', 3], ['dust', 2]]),
  },
  tallow_ghoul: {
    name: 'Tallow Ghoul', hp: [40, 45], art: 'ghoul', size: 'm',
    moves: { slam: { name: 'Slam', atk: 11 }, congeal: { name: 'Congeal', block: 8, buff: { blaze: 2 } }, gnaw: { name: 'Gnaw', atk: 5, hits: 2 } },
    ai: (e, k) => (k.turn === 0 && k.rng() < 0.4 ? 'congeal' : mix([['slam', 3], ['gnaw', 3], ['congeal', 2]])(e, k)),
  },
  gutter_eel: {
    name: 'Gutter Eel', hp: [26, 31], art: 'eel', size: 'm',
    moves: { bite: { name: 'Bite', atk: 8 }, coil: { name: 'Coil', block: 6, buff: { blaze: 1 } }, lash: { name: 'Tail Lash', atk: 4, debuff: { brittle: 1 } } },
    ai: mix([['bite', 3], ['coil', 2], ['lash', 2]]),
  },
  drowned_lamplighter: {
    name: 'Drowned Lamplighter', hp: [34, 38], art: 'lamplighter', size: 'm',
    moves: { swing: { name: 'Pole Swing', atk: 9 }, snuff: { name: 'Snuff Out', atk: 4, add: ['soot', 2, 'discard'] }, relight: { name: 'Relight', block: 10 } },
    ai: rotate('snuff', 'swing', 'relight', 'swing'),
  },
  bog_wisp: {
    name: 'Bog Wisp', hp: [18, 22], art: 'wisp', size: 's',
    moves: { sting: { name: 'Sting', atk: 4, debuff: { scorch: 2 } }, flare: { name: 'Marsh Flare', buffAll: { blaze: 2 } } },
    ai: mix([['sting', 3], ['flare', 1]]),
  },
  bellwether: {
    name: 'The Bellwether', hp: [76, 80], art: 'bell', size: 'l', elite: true,
    moves: { toll: { name: 'Toll', atk: 4, hits: 3 }, knell: { name: 'Knell', atk: 15, debuff: { brittle: 2 } }, resound: { name: 'Resound', block: 10, buff: { blaze: 2 } } },
    ai: rotate('toll', 'knell', 'resound'),
  },
  wax_twin: {
    name: 'Wax Twin', hp: [42, 46], art: 'twin', size: 'm', elite: true,
    moves: { press: { name: 'Press', atk: 9 }, harden: { name: 'Harden', block: 12 }, mould: { name: 'Remould', heal: 8, buff: { blaze: 1 } } },
    ai: mix([['press', 3], ['harden', 2], ['mould', 1]]),
    onAllyDeath: { buff: { blaze: 4 }, say: 'The other twin burns brighter.' },
  },
  mothmother: {
    name: 'The Mothmother', hp: [132, 132], art: 'mothmother', size: 'xl', boss: true,
    moves: {
      brood: { name: 'Brood', summon: ['lampmoth', 1], block: 8 }, gale: { name: 'Wing Gale', atk: 7, hits: 2, debuff: { dim: 1 } },
      devour: { name: 'Devour Light', atk: 16 }, molt: { name: 'Molt', block: 12, buff: { blaze: 1 } },
    },
    ai: (e, k) => {
      const order = ['brood', 'gale', 'devour', 'molt'];
      const m = order[k.turn % 4];
      return m === 'brood' && k.allies >= 2 ? 'molt' : m;
    },
  },

  // ---------- Act II: the Wax Cathedral ----------
  choir_wick: {
    name: 'Choir Wick', hp: [30, 34], art: 'choir', size: 's',
    moves: { hymn: { name: 'Hymn', buffAll: { blaze: 2 } }, shriek: { name: 'Shriek', atk: 8, debuff: { brittle: 1 } } },
    ai: mix([['shriek', 3], ['hymn', 2]]),
  },
  melted_saint: {
    name: 'Melted Saint', hp: [58, 64], art: 'saint', size: 'l',
    moves: { weep: { name: 'Weep Wax', atk: 13 }, drip: { name: 'Drip', atk: 6, add: ['soot', 1, 'draw'] }, harden: { name: 'Harden', block: 14 } },
    ai: mix([['weep', 3], ['drip', 2], ['harden', 2]]),
  },
  censer_bearer: {
    name: 'Censer Bearer', hp: [46, 50], art: 'censer', size: 'm',
    moves: { swing: { name: 'Censer Swing', atk: 10, debuff: { scorch: 3 } }, fume: { name: 'Choking Fume', debuff: { dim: 2, brittle: 1 } } },
    ai: rotate('fume', 'swing', 'swing'),
  },
  wax_hound: {
    name: 'Wax Hound', hp: [32, 36], art: 'hound', size: 'm',
    moves: { bite: { name: 'Savage Bite', atk: 6, hits: 2 }, howl: { name: 'Howl', block: 5, buff: { blaze: 2 } } },
    ai: mix([['bite', 3], ['howl', 1]]),
  },
  abbess: {
    name: 'Candlewright Abbess', hp: [118, 122], art: 'abbess', size: 'l', elite: true,
    moves: { vigil: { name: 'Vigil', block: 15, buffAll: { blaze: 2 } }, smite: { name: 'Smite', atk: 22 }, sermon: { name: 'Sermon', debuff: { dim: 2, brittle: 2 } } },
    ai: rotate('sermon', 'smite', 'vigil', 'smite'),
  },
  reliquary: {
    name: 'The Reliquary', hp: [92, 96], art: 'reliquary', size: 'l', elite: true, start: { spines: 3 },
    moves: { crush: { name: 'Crush', atk: 14 }, grind: { name: 'Grind', atk: 5, hits: 3 }, seal: { name: 'Seal', block: 18 } },
    ai: mix([['crush', 2], ['grind', 2], ['seal', 1]]),
  },
  waxen_prior: {
    name: 'The Waxen Prior', hp: [240, 240], art: 'prior', size: 'xl', boss: true,
    moves: {
      anoint: { name: 'Anoint', buff: { blaze: 2 }, add: ['soot', 2, 'draw'] }, rain: { name: 'Molten Rain', atk: 6, hits: 4 },
      seal: { name: 'Seal of Wax', block: 25, buff: { veil: 1 } }, judgement: { name: 'Judgement', atk: 28 },
      choir: { name: 'Call the Choir', summon: ['choir_wick', 2] },
    },
    ai: (e, k) => {
      if (k.hpFrac < 0.5 && !k.hist.includes('choir')) return 'choir';
      return ['anoint', 'rain', 'seal', 'judgement'][k.turn % 4];
    },
  },

  // ---------- Act III: the Hollow Wick ----------
  lightless_shade: {
    name: 'Lightless Shade', hp: [44, 48], art: 'shade', size: 'm',
    moves: { drain: { name: 'Drain', atk: 10, heal: 6 }, fade: { name: 'Fade', block: 10, buff: { veil: 1 } } },
    ai: mix([['drain', 3], ['fade', 1]]),
  },
  gloam_sentinel: {
    name: 'Gloam Sentinel', hp: [70, 76], art: 'sentinel', size: 'l',
    moves: { cleave: { name: 'Cleave', atk: 16 }, bulwark: { name: 'Bulwark', block: 16 }, glare: { name: 'Glare', debuff: { brittle: 2, dim: 1 } } },
    ai: rotate('glare', 'cleave', 'bulwark', 'cleave'),
  },
  cinderwraith: {
    name: 'Cinderwraith', hp: [38, 42], art: 'wraith', size: 'm',
    moves: { singe: { name: 'Singe', atk: 6, debuff: { scorch: 4 } }, flurry: { name: 'Ember Flurry', atk: 3, hits: 3 } },
    ai: mix([['singe', 2], ['flurry', 2]]),
    onDeath: { hurt: 8, say: 'The wraith bursts into cinders.' },
  },
  umbral_moth: {
    name: 'Umbral Moth', hp: [24, 28], art: 'umbral', size: 's',
    moves: { swoop: { name: 'Swoop', atk: 9 }, dust: { name: 'Eclipse Dust', debuff: { dim: 2 } } },
    ai: mix([['swoop', 3], ['dust', 1]]),
  },
  corwin_echo: {
    name: 'Echo of Corwin', hp: [158, 162], art: 'echo', size: 'l', elite: true,
    moves: { recall: { name: 'Recall', block: 12, buff: { blaze: 3 } }, flare: { name: 'Stolen Flare', atk: 8, hits: 2, debuff: { scorch: 3 } }, snuff: { name: 'Snuff', add: ['soot', 3, 'discard'], debuff: { dim: 2 } } },
    ai: rotate('snuff', 'flare', 'recall', 'flare'),
  },
  the_dimmer: {
    name: 'The Dimmer', hp: [340, 340], art: 'dimmer', size: 'xl', boss: true,
    moves: {
      swallow: { name: 'Swallow Light', atk: 10, debuff: { wane: 1 } }, gather: { name: 'Gather Dark', block: 20, buff: { blaze: 2 } },
      eclipse: { name: 'Eclipse', atk: 34 }, unmake: { name: 'Unmake', atk: 7, hits: 3 }, hollow: { name: 'Hollow', add: ['dread', 1, 'discard'], debuff: { brittle: 2 } },
      wake: { name: 'Wake', buff: { blaze: 3, veil: 2 }, heal: 30 },
    },
    ai: (e, k) => {
      if (k.hpFrac < 0.5 && !k.hist.includes('wake')) return 'wake';
      if (k.hist[k.hist.length - 1] === 'gather') return 'eclipse';
      return ['swallow', 'unmake', 'hollow', 'gather'][k.turn % 4];
    },
  },
};

// the fights of each act: easy ones come first (the first three fights of an act)
export const ENCOUNTERS = {
  1: {
    easy: [['lampmoth', 'lampmoth'], ['gutter_eel'], ['bog_wisp', 'lampmoth']],
    normal: [['tallow_ghoul'], ['drowned_lamplighter'], ['gutter_eel', 'lampmoth'], ['lampmoth', 'lampmoth', 'lampmoth'], ['bog_wisp', 'bog_wisp'], ['drowned_lamplighter', 'lampmoth']],
    elite: [['bellwether'], ['wax_twin', 'wax_twin']],
    boss: [['mothmother']],
  },
  2: {
    easy: [['choir_wick', 'wax_hound'], ['censer_bearer'], ['wax_hound', 'wax_hound']],
    normal: [['melted_saint'], ['censer_bearer', 'choir_wick'], ['wax_hound', 'choir_wick', 'choir_wick'], ['melted_saint', 'choir_wick'], ['censer_bearer', 'wax_hound']],
    elite: [['abbess'], ['reliquary']],
    boss: [['waxen_prior']],
  },
  3: {
    easy: [['lightless_shade'], ['umbral_moth', 'umbral_moth'], ['cinderwraith']],
    normal: [['gloam_sentinel'], ['lightless_shade', 'umbral_moth'], ['cinderwraith', 'cinderwraith'], ['umbral_moth', 'umbral_moth', 'umbral_moth'], ['gloam_sentinel', 'umbral_moth']],
    elite: [['corwin_echo'], ['gloam_sentinel', 'cinderwraith']],
    boss: [['the_dimmer']],
  },
};

export const ACTS = {
  1: { name: 'The Drowned Market', short: 'Act I' },
  2: { name: 'The Wax Cathedral', short: 'Act II' },
  3: { name: 'The Hollow Wick', short: 'Act III' },
};
