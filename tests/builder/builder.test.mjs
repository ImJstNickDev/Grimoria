import assert from 'node:assert/strict';
import { test } from 'node:test';
import { chromium } from 'playwright-core';
import { catalogBatchJourney } from './catalog-batch.test.mjs';
import { catalogLoadingJourney } from './catalog-loading.mjs';
import { characterFirstJourney } from './character-first-journey.mjs';
import { guidedExitJourney } from './exit-journey.mjs';
import { rulesRuntimeJourney } from './rules-runtime-journey.mjs';
import { campaignNavigationJourney, offlineThemeJourney, playerPreferencesJourney } from './workspace-journey.mjs';
import {
  conditionalOriginsJourney, confirmLegacySheet, guidedJourney, legacyPrintingJourney, preparedGuidedJourney, previewRaceJourney,
  publishDefinition, publishedDraftJourney, responsiveSheets, resumeLegacyGuidedJourney,
  selectionCardsJourney, simpleGuidedJourney, thumbnailJourney, v042DraftJourney, wizardProgressJourney,
} from './journey.mjs';
import {
  activateDraft, content, createDraft, draftChoice, physicalScores, provision, readSheet, saveDraft, woundedState,
} from './support.mjs';

test('Character Builder con PostgreSQL e pack sintetici', { timeout: 240_000 }, async t => {
  const browser = await chromium.launch({ executablePath: process.env.GRIMORIA_BUILDER_BROWSER });
  t.after(() => browser.close());
  const environment = await provision(browser);
  const { path, dm, player, transcriber, reconstruction, challenger, legacy, ref, releases } = environment;

  await t.test('Scheda e regia espongono i comandi consentiti e conservano il focus da tastiera', async () => {
    await campaignNavigationJourney(environment);
  });

  await t.test('tema e densità persistono con la precedenza prevista fra account e campagna', async () => {
    await playerPreferencesJourney(browser, environment);
  });

  await t.test('la PWA riapre offline in entrambi i temi e carica i caratteri locali', async () => {
    await offlineThemeJourney(browser);
  });

  await t.test('le tappe raggiunte restano navigabili dopo salvataggio e riapertura', async () => {
    await wizardProgressJourney(environment);
  });

  await t.test('il Character Builder protegge la tappa e le bozze durante l’uscita', async () => {
    await guidedExitJourney(environment);
  });

  await t.test('l’intero PHB 2014 è escluso e il supplemento 5e rimane selezionabile', async () => {
    const { value: catalog } = await player.request(`${path}/builder/catalog`);
    for (const id of [content.sounder, content.saltfolk, content.lamplighter, content.fogSignal, content.foldsmith]) {
      assert.deepEqual(catalog.entries.find(entry => entry.reference.entryId === id)?.reference, ref(id));
    }
    assert.ok(catalog.entries.every(entry => entry.source !== 'leggio2014'));
    await player.request(`${path}/catalog/entries/${content.olderClass}`, { status: 404 });
    await player.request(`${path}/catalog/entries/${content.olderSpecies}`, { status: 404 });
  });

  await t.test('l’apertura non scarica le pagine di armature e scudi e mantiene i riferimenti puntuali', async t => {
    await catalogLoadingJourney(environment, message => t.diagnostic(message));
  });

  await t.test('le miniature autorizzate si caricano dal pack e seguono il lock dei manuali', async () => {
    await thumbnailJourney(environment);
  });

  await t.test('sottoclassi condizionali, competenze distinte e aumenti parziali sopravvivono al salvataggio', async () => {
    await conditionalOriginsJourney(environment);
  });

  await t.test('stili, lingue, stagioni e Maestria separano scelta e consultazione', async () => {
    await selectionCardsJourney(environment);
  });

  await t.test('l’Owner importa più pack con dipendenze in un’unica transazione', async () => {
    await catalogBatchJourney(environment);
  });

  if (environment.releasedDrafts) {
    await t.test('le bozze salvate con v0.4.1 riprendono la tappa, le selezioni e i testi del profilo', async () => {
      await publishedDraftJourney(environment);
    });
  }

  await t.test('la bozza v0.4.2 preserva un aumento parziale e il Markdown originale', async () => {
    await v042DraftJourney(environment);
  });

  await t.test('il client riapre la bozza, attiva la scheda e sale di livello dopo lo sblocco', async () => {
    await guidedJourney(environment);
  });

  await t.test('una classe singola senza magia salva prima del profilo e completa tre livelli su tablet', async () => {
    await simpleGuidedJourney(environment);
  });

  await t.test('lignaggio, libro, preparazione e carrello rimangono coerenti orientando il tablet', async () => {
    await preparedGuidedJourney(environment);
  });

  await t.test('la bozza in formato v0.4 riprende la distribuzione multiclasse e completa il livello 8', async () => {
    await resumeLegacyGuidedJourney(environment);
  });

  await t.test('ricostruisce sette livelli multiclasse, usa homebrew e applica le modalità di CA', async () => {
    const policyPath = `${path}/builder/policy/armor-class`;
    const armorMode = mode => dm.request(policyPath, { method: 'PUT', body: { mode } });
    let draft = await createDraft(reconstruction, path, { mode: 'guided' });
    const draftPath = `${path}/builder/drafts/${draft.id}`;
    const lamplighter = ref(content.lamplighter);
    const sounder = ref(content.sounder);
    const build = {
      species: ref(content.saltfolk), background: ref(content.foldsmith),
      classes: [...Array(6).fill(lamplighter), sounder],
      abilities: { method: 'physical-rolls', scores: physicalScores }, choices: {},
    };
    draft = await saveDraft(reconstruction, path, draft, { name: 'Ada del Molo', targetLevel: 7, build });
    assert.equal(draft.evaluation.complete, false);
    const { id: training } = draftChoice(draft.evaluation, 'signals');
    const { id: wick } = draftChoice(draft.evaluation, 'warm-wick');
    const { id: lantern, options } = draftChoice(draft.evaluation, 'fog-signal');
    assert.equal(options.find(option => option.id === 'dual-sight')?.available, false);
    build.choices = { [training]: ['soundings', 'signals'], [wick]: ['warm-wick'], [lantern]: ['fog-signal'] };

    try {
      await armorMode('manual');
      draft = await saveDraft(reconstruction, path, draft, { build, policy: { armorClass: 13 } });
      assert.equal(draft.evaluation.armorClassPolicy.mode, 'manual');
      assert.ok(draft.evaluation.armorClassPolicy.rule);
      assert.equal(draft.evaluation.armorClassPolicy.suggestedValue, null);
      assert.equal(draft.evaluation.armorClassPolicy.appliedValue, 13);

      await armorMode('assisted');
      draft = await saveDraft(reconstruction, path, draft, { policy: { acceptArmorClassSuggestion: true } });
      assert.equal(draft.evaluation.armorClassPolicy.mode, 'assisted');
      assert.equal(draft.evaluation.armorClassPolicy.suggestedValue, 12);
      assert.equal(draft.evaluation.armorClassPolicy.appliedValue, 12);

      await armorMode('automatic');
      draft = await saveDraft(reconstruction, path, draft, { policy: {} });
      assert.equal(draft.evaluation.armorClassPolicy.appliedValue, 12);
      const correction = { revision: draft.revision, kind: 'armor-class', value: 15, reason: 'Correzione annotata al tavolo' };
      await reconstruction.request(`${draftPath}/overrides`, { method: 'POST', body: correction, status: [403, 404] });
      const { value: recorded } = await dm.request(`${draftPath}/overrides`, { method: 'POST', body: correction, status: 201 });
      assert.equal(recorded.actorId, dm.id);
      assert.equal(recorded.reason, correction.reason);
      ({ value: draft } = await reconstruction.request(draftPath));
      assert.deepEqual(
        [draft.evaluation.armorClassPolicy.appliedValue, draft.evaluation.armorClassPolicy.corrected],
        [15, true],
      );

      const { value: waiver } = await dm.request(`${draftPath}/overrides`, {
        method: 'POST', status: 201,
        body: { revision: draft.revision, kind: 'feat-prerequisite', featRef: ref(content.splitVision), reason: 'Insegnamento al tavolo' },
      });
      assert.equal(waiver.actorId, dm.id);
      ({ value: draft } = await reconstruction.request(draftPath));
      assert.equal(draftChoice(draft.evaluation, 'dual-sight').options.find(option => option.id === 'dual-sight')?.available, true);
      build.choices[lantern] = ['dual-sight'];
      draft = await saveDraft(reconstruction, path, draft, { build });

      assert.equal(draft.evaluation.complete, true, JSON.stringify(draft.evaluation.issues));
      const { value: sheet } = await activateDraft(reconstruction, path, draft);
      assert.equal(sheet.status, 'active');
      assert.equal(sheet.state.level, 7);
      assert.equal(sheet.evaluation.armorClassPolicy.appliedValue, 15);
      assert.deepEqual(sheet.evaluation.classLevels.map(row => [row.class.entryId, row.level]).sort(), [
        [content.lamplighter, 6], [content.sounder, 1],
      ]);
      assert.deepEqual(sheet.build.abilities, build.abilities);
      assert.deepEqual(sheet.state.items.map(item => [item.reference?.entryId, item.quantity]), [[content.copperBox, 1]]);
      assert.ok(sheet.references.some(entry => entry.entryId === content.foldsmith && entry.releaseId === releases['qa.homebrew']));
      assert.ok(sheet.references.some(entry => entry.entryId === content.splitVision && entry.releaseId === releases['qa.supplement']));
      assert.equal(sheet.evaluation.stats.values['movement.walk'].value, 35);
    } finally {
      await armorMode('automatic');
    }
  });

  await t.test('una trascrizione ferita conserva lo stato e pubblica l’oggetto senza duplicarlo', async () => {
    const state = woundedState(ref);
    const draft = await createDraft(transcriber, path, { mode: 'transcription', legacyCharacterId: legacy.id });
    const ready = await saveDraft(transcriber, path, draft, {
      name: 'Tito delle Secche', transcription: state, targetLevel: 7,
      build: { ...draft.build, classes: Array(7).fill(ref(content.lamplighter)) },
    });
    const activated = await confirmLegacySheet(environment, ready);
    assert.equal(activated.id, legacy.id, 'La trascrizione completa l’identità già attiva');
    const sheet = await readSheet(transcriber, path, activated.id);
    assert.equal(sheet.status, 'active');
    for (const key of Object.keys(state)) assert.deepEqual(sheet.state[key], state[key], key);
    assert.ok(sheet.references.some(entry => entry.entryId === content.fogSignal && entry.releaseId === releases['qa.supplement']));

    const item = state.items[1];
    const definition = `${path}/characters/${sheet.id}/transcription/items/${item.id}/definition`;
    await transcriber.request(definition, { method: 'POST', body: {}, status: [403, 404] });
    const created = await publishDefinition(dm, sheet.name, item.name, `${path}/characters/${sheet.id}/inventory`);
    const replay = await dm.request(definition, { method: 'POST', body: {} });
    assert.equal(created.created, true);
    assert.equal(replay.value.created, false);
    assert.deepEqual(replay.value.reference, created.reference);
    const { entryId, releaseId, revision } = created.reference;
    const detailPath = `${path}/catalog/entries/${entryId}?releaseId=${releaseId}&revision=${revision}`;
    const { value: previous } = await dm.request(`${path}/catalog/lock`);
    await dm.request(`${path}/catalog/lock`, { method: 'PUT', body: {
      ruleset: '2024', releaseIds: [...previous.releaseIds, releaseId], expectedReleaseIds: previous.releaseIds,
    } });
    const { value: detail } = await dm.request(detailPath);
    assert.equal(detail.name, item.name);
    assert.equal(detail.description, item.description);
    await player.request(detailPath, { status: 404 });

    const reread = await readSheet(transcriber, path, sheet.id);
    assert.deepEqual(reread.state, sheet.state);
    const { value: roster } = await transcriber.request(`${path}/characters`);
    assert.deepEqual(roster.characters.map(character => [character.id, character.status, character.sheetBacked]), [[legacy.id, 'active', true]]);
    await player.request(`${path}/characters/${sheet.id}/sheet`, { status: [403, 404] });
  });

  await t.test('conferme concorrenti di due bozze lasciano una sola scheda attiva', async () => {
    const candidates = await Promise.all(['Nora tra i ponti', 'Nora al faro'].map(async name => {
      const draft = await createDraft(challenger, path, { mode: 'transcription' });
      return saveDraft(challenger, path, draft, { name, targetLevel: 7, transcription: woundedState(ref) });
    }));
    const attempts = await Promise.all(candidates.map(draft => activateDraft(challenger, path, draft, [201, 409])));
    assert.deepEqual(attempts.map(result => result.status).sort(), [201, 409]);
    const { value: winner } = attempts.find(result => result.status === 201);
    const { value: roster } = await challenger.request(`${path}/characters`);
    assert.deepEqual(roster.characters.filter(character => character.status === 'active').map(character => character.id), [winner.id]);
  });

  await t.test('le schede guidata e trascritta si aprono con tocco a 820 e 360 px', async () => {
    await responsiveSheets(browser, environment);
  });

  await t.test('l’anteprima scarta risposte precedenti alla scelta, al salvataggio e alla nuova autorizzazione', { timeout: 45_000 }, async () => {
    await previewRaceJourney(environment);
  });

  await t.test('Scheda privata, PF e storico si riallineano fra giocatori e Dungeon Master', async () => {
    await characterFirstJourney(browser, environment);
  });

  await t.test('Aiutare, Focus e tiri salvezza automatici con personaggi sintetici', { timeout: 45_000 }, async t => {
    await rulesRuntimeJourney(browser, environment.owner, t);
  });

  await t.test('deroghe ASI 2014 per bozza e avanzamento nello stesso catalogo misto', { timeout: 45_000 }, async () => {
    await legacyPrintingJourney(environment);
  });
});
