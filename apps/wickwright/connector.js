'use strict';
// Wickwright's tool for the AI connector (src/core/connector/tools.js): the player's progress, read
// through the app's own API. The saves themselves stay with the game.
const tools = [
  {
    name: 'wickwright_progress', write: false, title: 'Wickwright progress',
    description: 'The player’s progress in Wickwright, the deckbuilding roguelike: descents made, times the Wick was relit (wins), the deepest act reached, story chapter, memories found, Gloom levels unlocked, foes defeated, and the descent in progress (act, floor, health, deck size) if there is one.',
    input: {},
    run: async (ctx) => ctx.call('wickwright', 'GET', '/wickwright/api/profile'),
  },
];

module.exports = { tools };
