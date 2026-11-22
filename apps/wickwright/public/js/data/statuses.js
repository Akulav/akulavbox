// Statuses on Maren and on her foes. `decay`: 'turn' loses one at the end of its owner's turn,
// 'tick' is Scorch's own rule (hurts at the start of the owner's turn, then loses one), 'use' is spent
// by its own effect, and anything else stays for the fight.
export const STATUSES = {
  scorch: { name: 'Scorch', bad: true, decay: 'tick', color: '#ff8a3d', glyph: 'flame', text: (n) => `At the start of its turn, loses ${n} HP, then Scorch drops by 1.` },
  blaze: { name: 'Blaze', bad: false, color: '#ffb347', glyph: 'fist', text: (n) => `Attacks deal ${n} more damage.` },
  brittle: { name: 'Brittle', bad: true, decay: 'turn', color: '#9fd6ff', glyph: 'crack', text: (n) => `Takes 50% more damage from attacks. ${n} turn${n === 1 ? '' : 's'}.` },
  dim: { name: 'Dimmed', bad: true, decay: 'turn', color: '#a78bfa', glyph: 'eye', text: (n) => `Deals 25% less damage with attacks. ${n} turn${n === 1 ? '' : 's'}.` },
  tallow: { name: 'Tallow', bad: false, color: '#f5e6c4', glyph: 'drop', text: (n) => `Gains ${n} more Ward from cards.` },
  veil: { name: 'Veil', bad: false, decay: 'use', color: '#c4b5fd', glyph: 'veil', text: (n) => `Shrugs off the next ${n} debuff${n === 1 ? '' : 's'}.` },
  spines: { name: 'Spines', bad: false, color: '#fca5a5', glyph: 'spike', text: (n) => `Attackers take ${n} damage per hit.` },
  bank: { name: 'Sealed', bad: false, decay: 'use', color: '#fde68a', glyph: 'seal', text: () => 'Ward is kept at the start of the next turn.' },
  vigil: { name: 'Candle Vigil', bad: false, color: '#ffd27a', glyph: 'candle', text: (n) => `At the start of your turn, gain ${n} Ember${n === 1 ? '' : 's'}.` },
  hearth: { name: 'Hearthsong', bad: false, color: '#fdba74', glyph: 'hearth', text: (n) => `At the end of your turn, gain ${n} Ward.` },
  everflame: { name: 'Everflame', bad: false, color: '#ffe08a', glyph: 'sun', text: (n) => `At the start of your turn, gain ${n} Flame.` },
  pyre: { name: 'Pyre Heart', bad: false, color: '#ff6b4a', glyph: 'heart', text: (n) => `Your attacks apply ${n} Scorch.` },
  wane: { name: 'Waning', bad: true, decay: 'use', color: '#6d6a8a', glyph: 'moon', text: (n) => `Next turn, ${n} less Flame.` },
  grow: { name: 'Growing', bad: false, color: '#86efac', glyph: 'up', text: (n) => `At the end of its turn, gains ${n} Blaze.` },
};

// words on cards that get a tooltip
export const KEYWORDS = {
  Ward: 'Blocks damage until the start of your next turn.',
  Embers: 'Kept for the whole fight (up to 9). Some cards spend them.',
  Ember: 'Kept for the whole fight (up to 9). Some cards spend them.',
  Flame: 'Spent to play cards. Refilled every turn.',
  Burn: 'The card burns away for the rest of the fight.',
  Retain: 'Stays in your hand at the end of the turn.',
  Unplayable: 'Can’t be played.',
  Scorch: STATUSES.scorch.text('X'),
  Blaze: STATUSES.blaze.text('X'),
  Brittle: 'Takes 50% more damage from attacks.',
  Dimmed: 'Deals 25% less damage with attacks.',
  Tallow: 'Gain more Ward from cards.',
  Charm: 'Played once, stays in effect for the whole fight.',
};

export const MAX_EMBERS = 9;
