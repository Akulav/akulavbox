// The "?" stops of the map. Each choice has plain-data outcomes, done by engine/run.js `applyOps`:
//   hp (lose or heal, never below 1)  maxHp  wax  heal (% of max)  trinket (an id or 'random')
//   card (an id)  pick ('any', 'uncommon', 'rare': choose one of three)  remove (choose a card)
//   upgrade (n random cards)  temper (choose a card to upgrade)  curse (a card id)  memory (an id)
//   letter (Tamsin's next letter)  tincture ('random')  fight ([foes]: an ambush)
// `need(run)` greys a choice out; `cost` is said on the button.

export const EVENTS = [
  {
    id: 'bell', title: 'The Drowned Bell', acts: [1], art: 'bell',
    text: 'In the flooded square, something enormous and bronze turns slowly under the black water. Every so often it rings, and the sound comes up through your boots.',
    choices: [
      { label: 'Dive for the clapper', cost: 'Lose 8 HP', ops: [{ hp: -8 }, { trinket: 'clapper' }], result: 'The cold nearly stops your heart. You come up gasping, with the bell’s iron tongue in your arms.' },
      { label: 'Listen to it ring', cost: 'A memory', ops: [{ memory: 'bell' }, { heal: 10 }], result: 'You count the strokes. It rings an hour that no clock in Lowmere keeps anymore. Somehow it steadies you.' },
      { label: 'Walk on', ops: [], result: 'You leave the bell to its hour.' },
    ],
  },
  {
    id: 'shrine', title: 'The Moth Shrine', acts: [1], art: 'moth',
    text: 'A niche in the market wall, lined with pinned wings in careful rows. A single candle stub sits in the middle, unlit. A bowl holds old offerings of wax.',
    choices: [
      { label: 'Leave an offering', cost: '25 wax: remove a card', need: (r) => r.wax >= 25, ops: [{ wax: -25 }, { remove: 1 }], result: 'Something soft brushes your cheek in thanks. Your burden feels lighter.' },
      { label: 'Light the candle', cost: 'A memory', ops: [{ memory: 'shrine' }, { curse: 'dread' }, { pick: 'uncommon' }], result: 'The wings stir all at once. You feel watched the rest of the way down, but you learned something.' },
      { label: 'Take the wax', cost: '+40 wax, a Dread', ops: [{ wax: 40 }, { curse: 'dread' }], result: 'You pocket the offerings. The silence afterwards is very loud.' },
    ],
  },
  {
    id: 'pack', title: 'A Lamplighter’s Pack', acts: [1, 2], art: 'lantern',
    text: 'Half sunk in the silt: a lamplighter’s pack, its straps rotted through. Inside, a bottle still corked, a few coins of wax, and a damp logbook.',
    choices: [
      { label: 'Take the supplies', cost: 'A tincture, 20 wax', ops: [{ tincture: 'random' }, { wax: 20 }], result: 'Someone packed this carefully. You hope they didn’t need it.' },
      { label: 'Read the log', cost: 'A memory', ops: [{ memory: 'pack' }, { upgrade: 1 }], result: 'The handwriting gets shakier page by page. You learn a trick of the trade from it, all the same.' },
    ],
  },
  {
    id: 'merchant', title: 'The Tallow Merchant', acts: [1, 2], art: 'candle',
    text: 'A stall that shouldn’t be here, lit by a hundred thin candles. Its keeper has no face to speak of, only a wide, warm smile. “Everything has a price, wickwright. Even warmth.”',
    choices: [
      { label: 'Sell your warmth', cost: 'Lose 6 max HP: +90 wax', need: (r) => r.maxHp > 20, ops: [{ maxHp: -6 }, { wax: 90 }], result: 'You feel the cold settle somewhere permanent. The wax is very heavy.' },
      { label: 'Buy a candle', cost: '45 wax: an uncommon card', need: (r) => r.wax >= 45, ops: [{ wax: -45 }, { pick: 'uncommon' }], result: '“A fine choice. They all are.”' },
      { label: 'Decline', ops: [], result: 'The smile never changes as you walk away.' },
    ],
  },
  {
    id: 'pool', title: 'The Still Pool', acts: [1, 2, 3], art: 'pool',
    text: 'A pool so still it looks like glass. Your reflection holds a lantern too, but its flame is a different colour from yours.',
    choices: [
      { label: 'Gaze into it', cost: 'Upgrade 2 cards, a Dread', ops: [{ upgrade: 2 }, { curse: 'dread' }, { memory: 'pool' }], result: 'You stare until your reflection blinks first. Your hands remember things they never learned.' },
      { label: 'Drink from it', cost: 'Heal 15 HP', ops: [{ hp: 15 }], result: 'It tastes of nothing at all.' },
      { label: 'Look away', ops: [], result: 'Some reflections are better left alone.' },
    ],
  },
  {
    id: 'confession', title: 'The Wax Confessional', acts: [2], art: 'saint',
    text: 'A confessional booth, melted into a single shape. A voice inside whispers, endlessly, a confession nobody has come to hear.',
    choices: [
      { label: 'Confess something', cost: 'Lose 5 HP: remove a card', ops: [{ hp: -5 }, { remove: 1 }], result: 'You tell it about the time you let a candle go out on purpose. The booth sighs.' },
      { label: 'Hear its confession', cost: 'A memory', ops: [{ memory: 'confession' }, { heal: 8 }], result: 'You listen to the end. It doesn’t stop, but it sounds lighter.' },
      { label: 'Leave', ops: [], result: 'The whispering follows you a long way.' },
    ],
  },
  {
    id: 'choir', title: 'The Choir Without Mouths', acts: [2], art: 'choir',
    text: 'Rows of candle-folk stand in the nave, swaying. They have no mouths, and still they sing.',
    choices: [
      { label: 'Sing along', cost: 'Lose 4 HP: Hearthsong', ops: [{ hp: -4 }, { card: 'hearthsong' }, { memory: 'choir' }], result: 'You know the tune. You have always known it.' },
      { label: 'Cover your ears', ops: [{ heal: 6 }], result: 'You rest a while in the warm hum.' },
    ],
  },
  {
    id: 'library', title: 'The Melted Library', acts: [2], art: 'book',
    text: 'Shelves sagging like candles in the sun. Most books are fused shut, but a few still open: Guild ledgers, recipes, and one book of techniques.',
    choices: [
      { label: 'Study the techniques', cost: 'Choose a card', ops: [{ pick: 'any' }], result: 'You copy what you can before the pages run.' },
      { label: 'Read the ledgers', cost: 'A memory', ops: [{ memory: 'library' }], result: 'You find your own name, and close the book.' },
      { label: 'Burn the books for warmth', cost: 'Heal 20% HP', ops: [{ healPct: 20 }], result: 'They burn slowly, and smell of honey.' },
    ],
  },
  {
    id: 'corwin_lantern', title: 'An Abandoned Lantern', acts: [3], art: 'lantern', once: true,
    text: 'On a ledge above the void, a brass lantern burns with a fierce white flame. It has clearly burned for a very long time, on nothing at all.',
    choices: [
      { label: 'Take it', cost: 'Corwin’s Lantern', ops: [{ trinket: 'corwin_lantern' }, { memory: 'lantern' }], result: 'It is warm in your hand, and very, very heavy.' },
      { label: 'Leave it burning', ops: [{ heal: 10 }], result: 'You warm your hands at it, then leave it to keep watch.' },
    ],
  },
  {
    id: 'long_dark', title: 'The Long Dark', acts: [3], art: 'void',
    text: 'The path ahead is perfect black. Your lantern lights nothing: not the floor, not your own hands.',
    choices: [
      { label: 'Walk into it', cost: 'Lose 12 HP: a rare trinket', ops: [{ hp: -12 }, { trinket: 'rare' }, { memory: 'dark' }], result: 'You walk a long time, counting steps. At the end, something glints.' },
      { label: 'Feel your way around', cost: 'Lose 5 HP', ops: [{ hp: -5 }], result: 'Slow going, but you make it.' },
    ],
  },
  {
    id: 'letter', title: 'A Letter in Your Pack', acts: [1, 2, 3], art: 'letter', once: true, need: (run, meta) => !['letter1', 'letter2', 'letter3'].every((m) => meta.memories.includes(m)),
    text: 'Resting a moment, you find a folded letter tucked into your pack, sealed with Tamsin’s wax. She must have slipped it in before you left.',
    choices: [
      { label: 'Read it', cost: 'A memory', ops: [{ letter: true }, { heal: 5 }], result: 'You fold it carefully and keep it close.' },
    ],
  },
  {
    id: 'bones', title: 'A Fallen Wickwright', acts: [1, 2, 3], art: 'bones',
    text: 'Someone in a Guild apron sits against the wall, long dead, a candle stub burned down to nothing in their hand.',
    choices: [
      { label: 'Take their tools', cost: 'A rare card', ops: [{ pick: 'rare' }, { curse: 'dread' }], result: 'The tools fit your hands perfectly. That doesn’t comfort you.' },
      { label: 'Bury them', cost: 'Heal 12, a memory', ops: [{ hp: 12 }, { memory: 'bones' }], result: 'You cover them with what stones you can find and light a match for them.' },
    ],
  },
  {
    id: 'ambush', title: 'Moths in the Rafters', acts: [1], art: 'moth',
    text: 'The rafters above you are thick with folded wings. A purse of wax glints in the middle of the floor, right below them.',
    choices: [
      { label: 'Grab the purse', cost: '+50 wax, a fight', ops: [{ wax: 50 }, { fight: ['lampmoth', 'lampmoth', 'lampmoth'] }], result: 'The rafters explode into wings.' },
      { label: 'Tiptoe past', ops: [], result: 'You hold your breath until you’re well clear.' },
    ],
  },
];
