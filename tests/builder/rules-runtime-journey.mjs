import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { activateDraft, api, createDraft, invite, saveDraft } from './support.mjs';

const campaignName = 'Il ponte delle prove fisiche';
const helperName = 'Guida delle secche';
const playerName = 'Custode dello strumento';
const creatureName = 'Custode di vetro';
const saveName = 'Onda di vetro';
const toolName = 'Attrezzi del fogliame';
const helpTitle = 'Riparare il parapetto';
const automaticTitle = 'Schivare il frammento di vetro';
const damageType = 'damage-type.rules-runtime.damagetype-force';
const creatureEntry = 'creature.rules-runtime.glass-warden';
const dieEntry = 'effect.rules-runtime.save-die';
const button = (within, name) => within.getByRole('button', { name, exact: true });
const heading = (within, name) => within.getByRole('heading', { name, exact: true });
const navigation = page => page.getByRole('navigation', { name: 'Navigazione campagna' });

function entry(kind, id, name, data, relations = []) {
  return { id, kind, source: 'rules-runtime', revision: 1, visibility: 'public', data, relations,
    translations: {
      en: { name, description: 'Synthetic campaign entry.' },
      it: { name, description: `${name} della campagna sintetica.` },
    } };
}

const pack = {
  manifest: {
    schemaVersion: 1, id: 'qa.rules-runtime', version: '1.0.0', name: 'Prove fisiche sintetiche', languages: ['en', 'it'],
    sources: [{ id: 'rules-runtime', name: 'Prove fisiche sintetiche', edition: '2024', family: 'rules-runtime' }],
    dependencies: [],
  },
  entries: [
    entry('action', 'action.rules-runtime.assist', 'Aiutare con uno strumento', {
      economy: 'action', help: { version: 1, check: 'proficientSkillOrTool', attack: 'firstAlly', expires: 'startOfHelperNextTurn' },
    }),
    entry('damage-type', damageType, 'Forza', {}),
    entry('effect', dieEntry, 'Dado di prova', {
      effectLifecycle: { version: 1, savingThrowAdvantages: ['dex'],
        physicalRollBonus: { scopes: ['save'], sign: 'subtract', count: 1, sides: 4, consume: 'nextEligibleRoll' } },
    }),
    entry('creature', creatureEntry, creatureName, { statBlock: {
      type: 'Costrutto', size: 'medium', armorClass: 10, hitPoints: 36,
      movement: [{ mode: 'walk', feet: 30 }], abilities: { str: 10, dex: 10, con: 10, int: 10, wis: 10, cha: 10 },
      actions: [{ name: saveName, description: 'Onda di prova.', damage: [{ type: { target: damageType }, dice: { count: 2, sides: 6 } }] }],
      actionEconomy: { version: 1, recharge: [{ id: 'glass-wave', section: 'actions', index: 0, minimum: 6,
        physicalSave: { ability: 'dex', dc: 14, success: 'none' } }] },
    } }),
  ],
};

async function sheet(actor, path, name) {
  const draft = await createDraft(actor, path, { mode: 'transcription' });
  const ready = await saveDraft(actor, path, draft, { name, targetLevel: 1, build: {}, transcription: {
    level: 1, hitPoints: { current: 20, maximum: 20 }, abilityScores: {
      strength: 10, dexterity: 16, constitution: 12, intelligence: 10, wisdom: 12, charisma: 10,
    },
  } });
  return (await activateDraft(actor, path, ready)).value;
}

function network(page, path, method, action) {
  return page.waitForResponse(response => {
    const request = response.request();
    return new URL(response.url()).pathname === '/api/v1' + path && request.method() === method
      && (!action || request.postDataJSON()?.action === action || request.postDataJSON()?.kind === action);
  });
}

async function submitted(response, expected = 200) {
  const result = await response;
  assert.equal(result.status(), expected, await result.text());
  return result.request().postDataJSON();
}

export async function rulesRuntimeJourney(browser, owner, t) {
  const { value: campaign } = await owner('/campaigns', { method: 'POST', status: 201, body: { name: campaignName } });
  const path = `/campaigns/${campaign.id}`;
  const { value: release } = await owner('/admin/catalog/install', { method: 'POST', body: pack });
  assert.equal(release.status, 'installed');
  const contexts = await Promise.all(Array.from({ length: 3 }, () => browser.newContext({ baseURL: process.env.GRIMORIA_PUBLIC_ORIGIN })));
  try {
    const [dm, helper, player] = contexts.map(context => ({ context, request: api(context) }));
    await invite(owner, dm.request, path, 'rules-runtime-dm', 'Il Dungeon Master', 'dm');
    await invite(owner, helper.request, path, 'rules-runtime-helper', helperName);
    await invite(owner, player.request, path, 'rules-runtime-player', playerName);
    await dm.request(`${path}/catalog/lock`, { method: 'PUT', body: {
      ruleset: '2024', releaseIds: [release.releaseId], expectedReleaseIds: [],
    } });
    const [guide, beneficiary] = await Promise.all([sheet(helper, path, helperName), sheet(player, path, playerName)]);
    const combatPath = `${path}/combat`;
    await dm.request(`${path}/sessions`, { method: 'POST', body: {} });

    const view = async () => (await dm.request(combatPath)).value;
    async function combat(kind, payload) {
      const current = await view();
      return (await dm.request(`${combatPath}/commands`, { method: 'POST', body: {
        protocolVersion: 1, commandId: randomUUID(), expectedMembershipEpoch: current.membershipEpoch,
        expectedSessionId: current.sessionId, expectedRevision: current.active?.revision ?? 0,
        encounterId: current.active?.id ?? null, kind, payload,
      } })).value;
    }
    await combat('startEncounter', { title: 'Ponte di vetro', mode: 'hidden', characters: [guide.id, beneficiary.id],
      creatures: [{ name: creatureName, kind: 'enemy', quantity: 1,
        reference: { releaseId: release.releaseId, entryId: creatureEntry, revision: 1 } }],
    });
    const participant = (state, name) => state.active.participants.find(candidate => candidate.name === name);
    const participants = await view();
    for (const [name, total] of [[helperName, 20], [creatureName, 15], [playerName, 10]]) {
      await combat('initiative', { rowId: participant(participants, name).rowId, total });
    }
    await combat('startTurns', {});
    const ally = participant(await view(), playerName);
    const pageErrors = [];
    async function open(actor) {
      const page = await actor.context.newPage();
      page.setDefaultTimeout(7500);
      page.on('pageerror', error => pageErrors.push(error.message));
      await page.goto('/');
      await page.getByRole('button', { name: new RegExp(campaignName, 'u') }).click();
      await heading(page, campaignName).waitFor();
      return page;
    }
    const [dmPage, playerPage] = await Promise.all([open(dm), open(player)]);
    async function combatPage(participantName) {
      await button(navigation(dmPage), 'Combattimento').click();
      await dmPage.getByRole('region', { name: 'Iniziativa', exact: true })
        .getByRole('button', { name: new RegExp(`^${participantName} `, 'u') }).click();
    }
    const interactions = async () => {
      await button(navigation(dmPage), 'RTDungeon').click();
      await button(dmPage.getByRole('navigation', { name: 'Sezioni RTDungeon' }), 'Interazioni').click();
    };
    const roll = (page, title) => page.locator('article.n-roll').filter({ has: heading(page, title) });
    async function compose(kind, title) {
      const form = dmPage.locator('.n-roll-form');
      if (!(await form.isVisible())) await button(dmPage, 'Nuova richiesta').click();
      await form.getByLabel('Tipo di tiro').selectOption(kind);
      await form.getByRole('checkbox', { name: playerName, exact: true }).check();
      await form.getByLabel('Titolo della richiesta').fill(title);
      return form;
    }
    async function createRoll(form, title) {
      const sent = network(dmPage, `${path}/narrative/rolls`, 'POST');
      await button(form, 'Invia richiesta').click();
      const posted = await submitted(sent);
      await heading(roll(dmPage, title), title).waitFor();
      const listing = (await dm.request(`${path}/narrative/rolls`)).value;
      return { posted, request: listing.items.find(item => item.label === title) };
    }

    await t.test('Aiutare per uno strumento raggiunge la prova strutturata del destinatario', async () => {
      await combatPage(helperName);
      const opener = button(dmPage, 'Registra Aiutare');
      await opener.click();
      const dialog = dmPage.getByRole('dialog', { name: 'Aiutare', exact: true });
      await dialog.getByLabel('Tiro da aiutare').selectOption('tool');
      await dialog.getByRole('combobox', { name: 'Alleato', exact: true }).selectOption({ label: playerName });
      await dialog.getByLabel('Strumento', { exact: true }).fill(toolName);
      await dialog.getByRole('checkbox', { name: 'Aiuto riservato ai partecipanti coinvolti' }).check();
      const confirmHelp = button(dialog, 'Conferma Aiutare');
      assert.equal(await confirmHelp.isDisabled(), true);
      await dialog.getByRole('checkbox', { name: /abbastanza vicino e chi aiuta ha la competenza/iu }).check();
      const grant = network(dmPage, `${combatPath}/commands`, 'POST', 'grantHelp');
      await confirmHelp.click();
      const { payload: helpCommand } = await submitted(grant);
      assert.equal(helpCommand.confirm, true);
      assert.deepEqual(helpCommand.scope, { kind: 'tool', tool: toolName });
      await dialog.waitFor({ state: 'hidden' });
      const help = (await view()).active.help[0];
      assert.deepEqual(help.allies, [ally.id]);
      assert.equal(help.secret, true);

      await interactions();
      await button(navigation(playerPage), 'RTDungeon').click();
      const form = await compose('skill', helpTitle);
      await form.getByLabel(/^Abilità/u).selectOption('sleight-of-hand');
      await form.getByLabel('Compito favorito da Aiutare (facoltativo)').fill('Compito rimasto in bozza');
      await form.getByLabel('Contesto per Aiutare').selectOption('tool');
      await form.getByLabel('Strumento usato nella prova (facoltativo)').fill(toolName);
      assert.equal(await form.getByLabel('Compito favorito da Aiutare (facoltativo)').count(), 0);
      const { posted, request } = await createRoll(form, helpTitle);
      assert.deepEqual([posted.kind, posted.stat, posted.helpContext], ['skill', 'skill.sleight-of-hand', { kind: 'tool', tool: toolName }]);
      const recipient = roll(playerPage, helpTitle);
      await recipient.getByText('Aiuto applicabile a questo tiro', { exact: true }).waitFor();
      await recipient.getByText('Vantaggio', { exact: true }).waitFor();
      assert.equal(await button(playerPage, 'Nuova richiesta').count(), 0);
      assert.equal(await recipient.getByText(helperName, { exact: true }).count(), 0);
      await helper.request(`${path}/narrative/rolls/${request.id}`, { status: 404 });
      await button(recipient, 'Inserisci totale').click();
      await recipient.getByRole('textbox', { name: 'Totale del tiro fisico, modificatori inclusi' }).fill('19');
      const answer = network(playerPage, `${path}/narrative/rolls/${request.id}/${beneficiary.id}`, 'PUT', 'answer');
      await button(recipient, 'Invia totale').click();
      const payload = await submitted(answer);
      assert.deepEqual([payload.total, payload.expectedHelpId], [19, help.id]);
      await roll(dmPage, helpTitle).getByText('Aiuto utilizzato', { exact: true }).waitFor();
      assert.deepEqual((await view()).active.help, []);
    });

    await t.test('Il Focus della creatura invalida il totale e registra il fallimento senza d20', async () => {
      await combat('nextTurn', {});
      const source = participant(await view(), creatureName);
      await combat('condition', { participantId: ally.id, operation: 'apply', effect: {
        name: '', description: '', reference: { packId: pack.manifest.id, packVersion: pack.manifest.version, entryId: dieEntry, revision: 1 },
        concentration: false, modifiers: [],
      } });
      await combatPage(creatureName);
      const opener = button(dmPage, 'Registra tiri salvezza');
      await opener.click();
      const dialog = dmPage.getByRole('dialog', { name: saveName, exact: true });
      try {
        const total = dialog.getByRole('spinbutton', { name: `Totale fisico di ${playerName}` });
        const preview = network(dmPage, `${combatPath}/saving-throws/preview`, 'POST');
        await dialog.getByRole('checkbox', { name: playerName, exact: true }).check();
        const offered = await preview;
        const selection = await submitted(offered);
        assert.deepEqual([selection.participantId, selection.targetIds], [source.id, [ally.id]]);
        const { offer } = (await offered.json()).targets[0];
        assert.equal(offer.mode, 'advantage');
        assert.ok(offer.physicalDice?.token);
        assert.deepEqual(offer.physicalDice.dice.map(({ sign, count, sides }) => [sign, count, sides]), [['subtract', 1, 4]]);
        await dialog.getByText(/Vantaggio\s*·\s*−1d4/u).waitFor();
        await total.fill('19');
        await player.request(`${combatPath}/saving-throws/preview`, { method: 'POST', body: selection, status: 404 });
        await combat('condition', { participantId: ally.id, operation: 'apply', effect: {
          name: '', description: '', condition: 'paralyzed', concentration: false, modifiers: [],
        } });
        await dialog.getByText('L’incontro è cambiato. Riapri la capacità per usare lo stato aggiornato.').waitFor();
        assert.equal(await total.inputValue(), '');
        assert.equal(await button(dialog, 'Registra esito').isEnabled(), false);
        await dmPage.keyboard.press('Escape');
        await dialog.waitFor({ state: 'hidden' });
        await dmPage.waitForFunction(() => document.activeElement?.textContent?.trim() === 'Registra tiri salvezza');
        await dmPage.keyboard.press('Enter');
        await dialog.waitFor();
        await dialog.getByRole('checkbox', { name: playerName, exact: true }).check();
        await dialog.getByText('Fallimento automatico previsto.', { exact: true }).waitFor();
        assert.equal(await total.count(), 0);
        await dialog.getByRole('textbox', { name: 'Forza · 2d6', exact: true }).fill('7');
        const command = network(dmPage, `${combatPath}/commands`, 'POST', 'creatureAction');
        await button(dialog, 'Registra esito').click();
        const recorded = (await submitted(command)).payload.physicalSave;
        assert.deepEqual(recorded.damage, [7]);
        assert.equal(recorded.targets[0].targetParticipantId, ally.id);
        assert.ok(!('total' in recorded.targets[0]) && !('expectedPhysicalDice' in recorded.targets[0]));
        await dialog.waitFor({ state: 'hidden' });
      } finally {
        if (await dialog.isVisible()) await dmPage.keyboard.press('Escape');
      }
    });

    await t.test('Il TS automatico di RTDungeon espone la conferma solo al Dungeon Master', async () => {
      await interactions();
      const form = await compose('save', automaticTitle);
      await form.getByLabel(/^Caratteristica/u).selectOption('dex');
      const { posted, request } = await createRoll(form, automaticTitle);
      assert.deepEqual([posted.kind, posted.stat, posted.helpContext], ['save', 'saving-throw.dex', undefined]);
      const dmRoll = roll(dmPage, automaticTitle), playerRoll = roll(playerPage, automaticTitle);
      await dmRoll.getByText('Fallimento automatico', { exact: true }).waitFor();
      await heading(playerRoll, automaticTitle).waitFor();
      assert.equal(await button(playerRoll, 'Inserisci totale').count(), 0);
      assert.equal(await button(playerRoll, 'Conferma fallimento automatico').count(), 0);
      assert.equal(await button(dmRoll, 'Correggi totale').count(), 0);
      const playerContext = (await player.request(`${path}/narrative/program`)).value;
      const rollPath = `${path}/narrative/rolls/${request.id}`;
      const responsePath = `${rollPath}/${beneficiary.id}`;
      const pending = request.recipients[0];
      assert.deepEqual([pending.status, pending.total, pending.automaticFailure], ['pending', null, true]);
      const denied = await player.request(responsePath, { method: 'PUT', status: 403, body: {
        protocolVersion: 1, commandId: randomUUID(), expectedMembershipEpoch: playerContext.membershipEpoch,
        expectedRevision: pending.revision, action: 'confirmFailure',
      } });
      assert.equal(denied.value.error.code, 'forbidden');
      const unchanged = (await dm.request(rollPath)).value.recipients[0];
      assert.deepEqual([unchanged.status, unchanged.total, unchanged.revision], ['pending', null, pending.revision]);
      const confirm = network(dmPage, responsePath, 'PUT', 'confirmFailure');
      await button(dmRoll, 'Conferma fallimento automatico').click();
      const payload = await submitted(confirm);
      assert.ok(!('total' in payload));
      await dmRoll.getByText('Risposta registrata', { exact: true }).waitFor();
      assert.equal(await button(dmRoll, 'Correggi totale').count(), 0);
      const answer = (await dm.request(rollPath)).value.recipients[0];
      assert.deepEqual([answer.status, answer.total, answer.automaticFailure], ['answered', null, true]);
    });
    assert.deepEqual(pageErrors, []);
  } finally {
    await Promise.all(contexts.map(context => context.close()));
  }
}
