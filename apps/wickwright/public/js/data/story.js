// The story, told across descents. Chapters open in order as things happen (engine/meta.js:
// `when` names the moment), and each new one is read at the start of the next descent. Memories are
// pieces found along the way (events, bosses); the Journal keeps them.

export const CHAPTERS = [
  {
    id: 'guttering', title: 'The Guttering', when: 'first',
    text: [
      'The sun went out three hundred years ago. Lowmere lived on anyway, by candle and lamp, every flame in the city lit from one source: the Wick, burning at the bottom of the Undercroft.',
      'Tonight every lamp in Lowmere is shrinking. Old Tamsin, the last master of the Chandlers’ Guild, presses a tinderbox into your hands. “The Wick is guttering, Maren. Somebody has to go down and trim it. I’m too old, and you’re all the Guild has left.”',
    ],
    sendoff: '“Mind the water, and mind your light. Down there, the dark is hungry.”',
  },
  {
    id: 'water', title: 'What the Water Keeps', when: 'ended',
    text: [
      'You wake on the workshop floor, smelling of river-mud, with no memory of climbing back. Tamsin is sitting beside you, sewing a new wick.',
      '“The Undercroft gives back what it can’t digest,” she says. “It gave you back. It didn’t give back the others.” She won’t say who the others were. On her bench, you count the cold stubs of six candles, each carved with an apprentice’s mark.',
    ],
    sendoff: '“Again, then. The Wick won’t wait for us to be ready.”',
  },
  {
    id: 'moths', title: 'The Moth’s Hunger', when: 'boss:mothmother',
    text: [
      'The Mothmother died singing, and in her song you heard a name: Corwin. The moths had followed his light down into the deep, generations ago, and had never stopped hungering for it.',
      'Back in the workshop, Tamsin goes very still at the name. “He was my first apprentice,” she says at last. “The best I ever had. He went down to trim the Wick forty years ago and never came back.”',
    ],
    sendoff: '“If you see Corwin down there… no. You won’t. Go on.”',
  },
  {
    id: 'saints', title: 'Saints of Wax', when: 'boss:waxen_prior',
    text: [
      'The Prior’s cathedral was built around the Wick’s upper flue, so the faithful could pray in its warmth. When the Guild sealed the flue to keep the city’s light for itself, the faithful stayed. They are still there, melted into their pews.',
      '“The Guild did a great many things to keep the lamps lit,” says Tamsin. “Sealing the cathedral was the kindest of them.”',
    ],
    sendoff: '“Below the cathedral there’s only the Hollow. I’ve never been. Nobody who went has come back.”',
  },
  {
    id: 'corwin', title: 'Corwin', when: 'meet:the_dimmer',
    text: [
      'At the bottom of everything, where the Wick should be, there is a black sun. It knows your name. It speaks with a voice worn thin by forty years of dark.',
      '“She sent you, didn’t she? She sent me too. I found the Wick dying, Maren, and I tried to carry all of it home to her, every last flame. It was too much light for one man to hold. So I held the dark instead.”',
    ],
    sendoff: '“He’s still in there,” Tamsin whispers. “Whatever he became. Bring him the light, if you can.”',
  },
  {
    id: 'relit', title: 'Relit', when: 'win',
    text: [
      'The black sun breaks, and inside it there is a small, stubborn ember: all that was left of Corwin. You cup it in your hands and lower it into the Wick’s cold cradle. The flame catches. Far above, every lamp in Lowmere flares white.',
      'Tamsin is waiting at the top of the stairs. She doesn’t ask. She sees the light in your lantern and starts to cry, and then to laugh. “He always did burn brightest at the end.”',
      'The Wick will gutter again one day. But Lowmere has a wickwright now. The Gloom below is deepening, too: go down again and see how far the dark goes.',
    ],
    sendoff: '“Deeper, then. Carry his flame with you.”',
  },
];

export const MEMORIES = {
  bell: { title: 'The Drowned Bell', text: 'The market bell rang every hour until the river rose over the square. Fishers say it still rings, underwater, for the hour Lowmere drowned.' },
  shrine: { title: 'The Moth Shrine', text: 'Somebody made a shrine to the moths: wings pinned in rows, and a note. “Take what light you want, but leave us the last candle.”' },
  pack: { title: 'A Lamplighter’s Log', text: '“Day 9. The lamps on Tallow Street lit themselves again. Nobody climbed the ladders. I’ve stopped telling the foreman.”' },
  pool: { title: 'The Still Pool', text: 'For a moment your reflection held a lantern you weren’t holding, and it looked very tired.' },
  confession: { title: 'The Confession', text: '“I helped seal the flue. The Guild paid me in candles. I burned every one of them trying to forget the singing.”' },
  choir: { title: 'The Choir Without Mouths', text: 'They sing one hymn, over and over, and it’s a lullaby. Tamsin used to hum it while she dipped candles.' },
  library: { title: 'The Melted Library', text: 'A ledger of the Guild: apprentices sent below, one every eight years. Corwin’s name is in Tamsin’s hand. So is yours.' },
  lantern: { title: 'Corwin’s Lantern', text: 'Scratched on the brass: “For T. I’ll bring it all home.” The glass is still warm.' },
  dark: { title: 'The Long Dark', text: 'In the deepest dark you heard someone counting candles, slowly, and losing count, and starting over.' },
  letter1: { title: 'Tamsin’s First Letter', text: '“Maren: in case you read this and I’m not there. Trim the Wick, don’t carry it. Carrying it is what goes wrong.”' },
  letter2: { title: 'Tamsin’s Second Letter', text: '“I told Corwin the same, and he didn’t listen. He always wanted to give me everything. I should have asked for less.”' },
  letter3: { title: 'Tamsin’s Third Letter', text: '“If he is still down there, tell him I kept his bench. Tell him the city never knew what it owed him.”' },
  bones: { title: 'A Fallen Wickwright', text: 'Their tinderbox bore the Guild’s mark and a date eighty years gone. Their candle had burned all the way down.' },
  mothmother: { title: 'The Mothmother’s Song', text: '“Corwin carried the sun, and we followed. Corwin dropped the sun, and we starved.”' },
  prior: { title: 'The Prior’s Last Prayer', text: '“Let the flue open. Let the warmth come back. Let us be wax, if we cannot be saints.”' },
  dimmer: { title: 'The Black Sun', text: 'It was never trying to put the Wick out. It was trying to keep it from burning anyone else.' },
};

// lines the bosses say as the fight begins
export const BOSS_LINES = {
  mothmother: 'Little light. Little lantern. We are SO hungry.',
  waxen_prior: 'Kneel, child of the Guild. Your masters sealed us in. Now you will stay with us.',
  the_dimmer: 'Turn back, Maren. Some light is too heavy to carry.',
};

// Gloom: the descent gets harder after the Wick is relit, one level at a time
export const GLOOM = [
  { level: 1, text: 'Foes have 10% more health.' },
  { level: 2, text: 'Elites start fights with 2 Blaze.' },
  { level: 3, text: 'You begin with a Dread in your deck.' },
  { level: 4, text: 'Hearths heal 20% instead of 30%.' },
  { level: 5, text: 'Bosses have 15% more health and start with 2 Blaze.' },
];
export const MAX_GLOOM = GLOOM.length;
