import assert from 'node:assert/strict';
import { readFile, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import {
  activateDraft, api, content, createDraft, password, saveDraft, standardScores,
} from '../builder/support.mjs';
import { evidence, origin, playwright, readBaseline } from './checkpoint-fixture.mjs';

import { addMagicToFixture } from '../builder/fixtures/magic.mjs';

const fixture = await readBaseline();
const context = await playwright.request.newContext({ baseURL: origin });
const request = api({ request: context });
const username = 'player-prepared';

try {
  const account = (await request('/auth/login', { method: 'POST', body: { username, password } })).value;
  const refs = new Map();
  for (const name of ['atlas', 'handbooks', 'estuary']) {
    const data = JSON.parse(await readFile(new URL('../builder/fixtures/' + name + '.json', import.meta.url), 'utf8'));
    if (fixture.magic) addMagicToFixture(name, data);
    for (const entry of data.entries) refs.set(entry.id, {
      packId: data.manifest.id, packVersion: data.manifest.version, entryId: entry.id, revision: entry.revision,
    });
  }
  const ref = id => {
    const value = refs.get(id);
    assert.ok(value, id);
    return value;
  };
  const path = fixture.path;
  const build = {
    species: ref(content.veilfolk), background: ref(content.buoyMaker), classes: Array(3).fill(ref(content.inkstitcher)),
    abilities: { method: 'standard-array', scores: standardScores }, choices: {},
    profile: { backstory: 'Quaderno riservato. Nerea legge le carte del cielo.' },
  };
  let draft = await saveDraft({ request }, path, await createDraft({ request }, path, { mode: 'guided' }), {
    targetLevel: 3, name: 'Nerea delle Correnti', build,
  });
  const preferredRefs = [
    content.mist, content.marginBinder, content.pageLight, content.fold, 'spell.atlante.storm', content.unbookedSpell,
  ];
  const preferredOptions = ['split', 'int-2-wis-1', 'str-2-dex-1', 'kit'];
  for (let attempt = 0; attempt < 18 && !draft.evaluation.complete; attempt++) {
    let changed = false;
    for (const group of draft.evaluation.choices) {
      const current = build.choices[group.id] ?? [];
      if (current.length >= group.min) continue;
      const candidates = group.options.filter(option => option.available !== false && !current.includes(option.id));
      const priority = option => {
        const rank = preferredRefs.indexOf(option.entry?.entryId);
        if (rank >= 0) return rank;
        const byOption = preferredOptions.indexOf(option.id);
        return byOption < 0 ? 100 : 10 + byOption;
      };
      const selected = candidates.sort((a, b) => priority(a) - priority(b))[0];
      if (!selected) continue;
      build.choices[group.id] = [...current, selected.id];
      changed = true;
      // The next response reflects prerequisites unlocked by this action.
      break;
    }
    if (!changed) break;
    draft = await saveDraft({ request }, path, draft, { build });
  }
  assert.equal(draft.evaluation.complete, true, JSON.stringify(draft.evaluation.issues));
  const { value: sheet } = await activateDraft({ request }, path, draft);
  assert.equal(sheet.status, 'active');
  assert.ok(sheet.references.some(ref => ref.entryId === content.fold));
  assert.ok(sheet.state.resources.some(pool => pool.kind === 'spellSlot' && pool.slotLevel === 1));
  assert.ok(sheet.state.resources.some(pool => pool.kind === 'spellSlot' && pool.slotLevel === 2));
  await writeFile(join(evidence, 'caster.json'), JSON.stringify({
    actor: { id: account.id, username }, id: sheet.id, name: sheet.name, resources: sheet.state.resources,
  }, null, 2), { mode: 0o600 });
  console.log('Personaggio guidato incantatore attivo con riferimenti agli incantesimi e slot per due cerchie.');
} finally {
  await context.dispose();
}
