// Trinkets: kept for the whole descent. The engine asks each one at its moments:
//   pickup(run)          once, when found
//   combatStart(x)       turnStart(x, turn)     turnEnd(x)     afterPlay(x, card)
//   onBurn(x)            combatEnd(run) → nothing
// and reads its numbers: flame (+Flame each turn), firstAttack (+damage of the fight's first attack),
// scorchPlus (+Scorch whenever Maren applies it), restPlus (+HP at a Hearth), choices (+card choices).
//   tier: starter, common, uncommon, rare, boss, event (only from a story event)
//   glyph: the picture (gfx/art.js)

export const TRINKETS = {
  tinderbox: { name: 'Tamsin’s Tinderbox', tier: 'starter', glyph: 'box', text: 'At the start of each fight, gain 2 Embers.', combatStart: (x) => x.embers(2) },

  snuffer: { name: 'Brass Snuffer', tier: 'common', glyph: 'snuffer', text: 'The first attack of each fight deals 8 more damage.', firstAttack: 8 },
  tallow_lump: { name: 'Tallow Lump', tier: 'common', glyph: 'drop', text: 'At the start of each fight, gain 6 Ward.', combatStart: (x) => x.ward(6, { raw: true }) },
  wing_charm: { name: 'Moth-Wing Charm', tier: 'common', glyph: 'moth', text: 'At the start of each fight, apply 1 Dimmed to ALL enemies.', combatStart: (x) => x.apply('dim', 1, 'all') },
  gilded_drip: { name: 'Gilded Drip', tier: 'common', glyph: 'coin', text: 'Win 12 more wax from every fight.', waxPlus: 12 },
  spare_wick: { name: 'Spare Wick', tier: 'common', glyph: 'wick', text: 'Resting at a Hearth heals 10 more HP.', restPlus: 10 },
  iron_wick: { name: 'Iron Wick', tier: 'common', glyph: 'wick', text: 'Raise your max HP by 8.', pickup: (run) => { run.maxHp += 8; run.hp += 8; } },
  salt_ring: { name: 'Salt Ring', tier: 'common', glyph: 'ring', text: 'At the start of each fight, gain 1 Veil.', combatStart: (x) => x.self('veil', 1) },
  ember_locket: { name: 'Ember Locket', tier: 'common', glyph: 'locket', text: 'Whenever a card Burns, gain 3 Ward.', onBurn: (x) => x.ward(3, { raw: true }) },

  lens: { name: 'Burning Lens', tier: 'uncommon', glyph: 'lens', text: 'Whenever you apply Scorch, apply 1 more.', scorchPlus: 1 },
  bellows_charm: { name: 'Bellows Charm', tier: 'uncommon', glyph: 'bellows', text: 'At the start of each turn, gain 1 Ember.', turnStart: (x) => x.embers(1) },
  clapper: { name: 'Bell Clapper', tier: 'event', glyph: 'bell', text: 'At the start of each fight, deal 5 damage to ALL enemies.', combatStart: (x) => x.dmg(5, { all: true, raw: true }) },
  rosary: { name: 'Wax Rosary', tier: 'uncommon', glyph: 'ring', text: 'After each fight, heal 4 HP.', combatEnd: (run) => { run.hp = Math.min(run.maxHp, run.hp + 4); } },
  smoke_glass: { name: 'Smoke Glass', tier: 'uncommon', glyph: 'lens', text: 'At the start of each fight, apply 1 Brittle to ALL enemies.', combatStart: (x) => x.apply('brittle', 1, 'all') },
  night_oil: { name: 'Night Oil', tier: 'uncommon', glyph: 'flask', text: 'Draw 2 more cards on the first turn of each fight.', firstDraw: 2 },
  thimble: { name: 'Chandler’s Thimble', tier: 'uncommon', glyph: 'thimble', text: 'Every third card you play in a turn gives 1 Flame.', afterPlay: (x) => { if (x.c.playedThisTurn % 3 === 0) x.flame(1); } },

  spool: { name: 'Old Spool', tier: 'rare', glyph: 'spool', text: 'Card rewards offer one more card.', choices: 1 },
  phial: { name: 'Phial of Dawn', tier: 'rare', glyph: 'flask', text: 'The first time you would fall, rise again with 30% of your HP. (Once.)' },
  ember_crown: { name: 'Ember Crown', tier: 'rare', glyph: 'crown', text: 'At the start of each fight, gain 2 Blaze.', combatStart: (x) => x.self('blaze', 2) },
  hourglass: { name: 'Wax Hourglass', tier: 'rare', glyph: 'hourglass', text: 'At the end of your turn, the leftmost card in your hand stays there.', keep: 1 },

  tallow_heart: { name: 'Heart of Tallow', tier: 'boss', glyph: 'heart', text: '+1 Flame every turn. Each fight, a Soot is shuffled into your draw pile.', flame: 1, combatStart: (x) => x.add('soot', 1, 'draw') },
  moth_eye: { name: 'Mothmother’s Eye', tier: 'boss', glyph: 'eye', text: '+1 Flame every turn. Draw 1 card fewer on the first turn of each fight.', flame: 1, firstDraw: -1 },
  halo: { name: 'Waxen Halo', tier: 'boss', glyph: 'halo', text: '+1 Flame every turn. You can no longer rest at Hearths.', flame: 1, noRest: true },
  prior_bell: { name: 'Prior’s Handbell', tier: 'boss', glyph: 'bell', text: '+1 Flame every turn. Enemies start each fight with 1 Blaze.', flame: 1, combatStart: (x) => x.buffFoes('blaze', 1) },

  corwin_lantern: { name: 'Corwin’s Lantern', tier: 'event', glyph: 'lantern', text: '+1 Flame every turn, but lose 1 HP at the start of each turn.', flame: 1, turnStart: (x) => x.loseHp(1) },
};

export const trinketsOf = (tier) => Object.keys(TRINKETS).filter((id) => TRINKETS[id].tier === tier);

// Tinctures: up to three, each drunk once, in a fight (or a heal anywhere)
export const TINCTURES = {
  fire_flask: { name: 'Flask of Fire', color: '#ff7a3d', target: 'enemy', text: 'Deal 20 damage to an enemy.', use: (x) => x.dmg(20, { raw: true }) },
  tallow_draught: { name: 'Tallow Draught', color: '#f5e6c4', target: 'self', text: 'Gain 12 Ward.', use: (x) => x.ward(12, { raw: true }) },
  spark_water: { name: 'Spark Water', color: '#ffd166', target: 'self', text: 'Gain 2 Flame.', use: (x) => x.flame(2) },
  salts: { name: 'Smelling Salts', color: '#9be7c4', target: 'self', text: 'Draw 3 cards.', use: (x) => x.draw(3) },
  mothdust: { name: 'Mothdust Vial', color: '#b69cff', target: 'enemy', text: 'Apply 3 Dimmed to an enemy.', use: (x) => x.apply('dim', 3) },
  brittle_oil: { name: 'Oil of Cracks', color: '#9fd6ff', target: 'enemy', text: 'Apply 3 Brittle to an enemy.', use: (x) => x.apply('brittle', 3) },
  drippings: { name: 'Healing Drippings', color: '#ff8fa3', target: 'self', anywhere: true, text: 'Heal 20% of your max HP.', use: (x) => x.heal(Math.round(x.maxHp * 0.2)) },
  kindling: { name: 'Kindling Brew', color: '#ffb347', target: 'self', text: 'Gain 3 Blaze.', use: (x) => x.self('blaze', 3) },
  ember_jar: { name: 'Jar of Embers', color: '#ff9f43', target: 'self', text: 'Gain 5 Embers.', use: (x) => x.embers(5) },
};
