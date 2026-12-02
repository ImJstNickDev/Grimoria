import assert from 'node:assert/strict';
import { networkRtt } from './performance-browser.mjs';
import { campaignName, content, createDraft, provision, saveDraft, standardScores } from './support.mjs';

export const button = (parent, name) => parent.getByRole('button', { name, exact: true });
const field = (parent, name) => parent.getByLabel(name, { exact: true }).and(parent.locator('input, select, textarea'));
const rosterLabel = /^(?:Scheda|Personaggi)$/u;
const navLabel = 'Navigazione della creazione guidata';
const notice = '.builder-workspace [role="status"]';
const steps = [
  'Specie', 'Lignaggio', 'Livello', 'Classe', 'Sottoclasse', 'Background', 'Punteggi di caratteristica', 'Privilegi di classe',
  'Competenze e lingue', 'Opzioni', 'Punti ferita', 'Incantesimi e trucchetti', 'Equipaggiamento e acquisti', 'Identità e profilo',
];
const entryKey = ({ packId, packVersion, entryId, revision }) => `${packId}/${packVersion}/${entryId}/${revision}`;
const preview = state => `${state.draftPath}/evaluate`;
const waiting = page => page.getByText('Aggiornamento delle scelte…', { exact: true }).waitFor({ state: 'hidden' });
const stepLabel = name => name === 'Classe e livello' ? 'Classe' : name;
const radio = (page, name) => page.getByRole('radio', { name, exact: true });
const tapLabel = control => control.locator('xpath=ancestor::label[1]').tap();

function controlMeasurement(target, path, checked = true) {
  return {
    target, path, feedback: [null, 'checked', checked],
    run: () => tapLabel(target),
  };
}

export async function roster(page, name) {
  await page.goto('/');
  await page.getByRole('button', { name }).tap();
  const nav = page.getByRole('navigation', { name: 'Navigazione campagna' });
  await nav.getByRole('button', { name: rosterLabel }).tap();
  await page.getByRole('heading', { name: rosterLabel }).waitFor();
}

export async function step(page, name) {
  const headings = page.locator('.wizard-heading').getByRole('heading');
  const destination = steps.indexOf(stepLabel(name));
  assert.ok(destination >= 0);
  let title = await headings.innerText();
  let position = steps.indexOf(stepLabel(title));
  assert.ok(position >= 0, title);
  const direction = Math.sign(destination - position);
  while (position !== destination) {
    await button(page.getByRole('navigation', { name: navLabel }), direction > 0 ? 'Avanti' : 'Indietro').tap();
    await headings.and(page.getByRole('heading', { name: title, exact: true })).waitFor({ state: 'hidden' });
    title = await headings.innerText();
    const next = steps.indexOf(stepLabel(title));
    assert.ok(next >= 0 && Math.sign(next - position) === direction
      && Math.abs(next - destination) < Math.abs(position - destination), title);
    position = next;
  }
}

async function setupDraft(environment, actor, name, classId, speciesId, wizardStep = 'species') {
  const { path, ref } = environment;
  const draft = await createDraft(actor, path, { mode: 'guided' });
  const build = {
    species: ref(speciesId), background: ref(content.foldsmith), classes: [ref(classId)],
    abilities: { method: 'standard-array', scores: standardScores }, choices: {},
  };
  return saveDraft(actor, path, draft, { name, build, wizardStep });
}

async function openDraft(context, path, draft, rttMs) {
  const page = await context.newPage();
  await networkRtt(context, page, rttMs);
  await roster(page, campaignName);
  return { page, draftPath: `/api/v1${path}/builder/drafts/${draft.id}`, draft };
}

async function picker(page, currentLabel, previousLabel) {
  const group = name => page.getByRole('group', { name, exact: true });
  const opener = button(group(currentLabel).or(group(previousLabel)), 'Apri il Compendium');
  await opener.tap();
  const dialog = page.getByRole('dialog', { name: `Compendium · ${currentLabel}`, exact: true })
    .or(page.getByRole('dialog', { name: `Compendium · ${previousLabel}`, exact: true }));
  await dialog.waitFor();
  return dialog;
}

function spellMeasurement(state, dialog, name, selected) {
  return {
    target: button(dialog, `${selected ? 'Rimuovi' : 'Aggiungi'} ${name}`),
    path: preview(state),
    feedback: ['.spell-dialog[open] [aria-live="polite"]', 'text', `${selected ? 0 : 1} / 1 selezionati`],
  };
}

async function readyToActivate(environment, index) {
  const { challenger, path } = environment;
  let draft = await setupDraft(environment, challenger, `Collaudo attivazione ${index + 1}`,
    content.sounder, content.saltfolk, 'profile');
  for (let pass = 0; !draft.evaluation.complete && pass < 10; pass++) {
    const choices = { ...draft.build.choices };
    let changed = false;
    for (const group of draft.evaluation.choices) {
      if ((choices[group.id]?.length ?? 0) >= group.min) continue;
      const options = group.options.filter(option => option.available).slice(0, group.min);
      if (options.length === group.min) {
        choices[group.id] = options.map(option => option.id);
        changed = true;
      }
    }
    assert.ok(changed, 'La fixture deve poter completare i requisiti');
    draft = await saveDraft(challenger, path, draft, { build: { ...draft.build, choices }, wizardStep: 'profile' });
  }
  assert.ok(draft.evaluation.complete);
  return draft;
}

export async function prepare({ browser, rttMs, extraEntries, activations = 1 }) {
  const environment = await provision(browser, { extraEntries, performance: true });
  const { path, ref, prepared, simple } = environment;
  const preparedDraft = await setupDraft(environment, prepared, 'Collaudo incantatore', content.inkstitcher, content.veilfolk);
  const simpleDraft = await setupDraft(environment, simple, 'Collaudo competenze', content.lamplighter, content.saltfolk);
  const caster = await openDraft(prepared.context, path, preparedDraft, rttMs);
  const martial = await openDraft(simple.context, path, simpleDraft, rttMs);
  const lamplighter = 'Lanternaio della bruma';
  const sounder = 'Scandagliatore dei canali';
  const initialClass = field(martial.page, 'Classe iniziale').and(martial.page.locator('select'));
  const openButton = state => button(state.page, `Riprendi bozza ${state.draft.name}`);
  async function ensureOpen(state) {
    if (!await state.page.locator('[data-builder-editor]').isVisible()) await openButton(state).tap();
    await state.page.getByRole('navigation', { name: navLabel }).waitFor();
  }
  async function chooseFunds() {
    await ensureOpen(caster);
    await step(caster.page, 'Equipaggiamento e acquisti');
    const funds = caster.page.getByRole('radio', { name: 'Fondo per il viaggio', exact: true });
    const summary = caster.page.locator('.kit-heading').getByText('Fondo per il viaggio', { exact: true });
    if (!await summary.isVisible() && !await funds.isChecked()) {
      await tapLabel(funds);
      await waiting(caster.page);
    }
    await field(caster.page, 'Cerca nel catalogo').fill('Vetrino da mappa');
  }
  let activation;
  let activeSheet;
  const actions = [
    {
      name: 'apertura-bozza',
      page: caster.page,
      measurement: () => ({
        target: openButton(caster), path: caster.draftPath, method: 'GET',
        feedback: ['[data-builder-editor]', 'present', true],
        confirmation: [`nav[aria-label="${navLabel}"]`, 'present', true],
      }),
      after: () => button(caster.page, 'Torna ai personaggi').or(button(caster.page, 'Tutti i personaggi')).tap(),
    },
    {
      name: 'lignaggio',
      page: caster.page,
      before: async () => {
        await ensureOpen(caster);
        const species = 'Gente delle vele';
        await radio(caster.page, species)
          .or(field(caster.page, 'Specie').locator('option', { hasText: species }))
          .first().waitFor({ state: 'attached' });
        await waiting(caster.page);
        // v0.4.1 keeps lineage choices on the species screen.
        if (!await radio(caster.page, 'Sangue di foschia').count()) await step(caster.page, 'Lignaggio');
      },
      measurement: index => controlMeasurement(
        radio(caster.page, index % 2 ? 'Mani di canna' : 'Sangue di foschia'), preview(caster),
      ),
    },
    {
      name: 'libro',
      page: caster.page,
      before: async () => {
        await ensureOpen(caster);
        await step(caster.page, 'Incantesimi e trucchetti');
        caster.book = await picker(caster.page, 'Da aggiungere al libro', 'Libro degli incantesimi');
      },
      measurement: index => spellMeasurement(caster, caster.book, 'Piega delle correnti', Boolean(index % 2)),
      done: () => button(caster.book, 'Chiudi il Compendium').tap(),
    },
    {
      name: 'preparazione',
      page: caster.page,
      before: async () => {
        await ensureOpen(caster);
        await step(caster.page, 'Incantesimi e trucchetti');
        const book = await picker(caster.page, 'Da aggiungere al libro', 'Libro degli incantesimi');
        const add = button(book, 'Aggiungi Piega delle correnti');
        if (await add.isVisible()) {
          await add.tap();
          await waiting(caster.page);
        }
        await button(book, 'Chiudi il Compendium').tap();
        caster.preparation = await picker(caster.page, 'Da preparare', 'Incantesimi preparati');
        await button(caster.preparation, 'Piega delle correnti').waitFor();
        assert.equal(await button(caster.preparation, 'Sigillo di carta').count(), 0);
      },
      measurement: index => spellMeasurement(caster, caster.preparation, 'Piega delle correnti', Boolean(index % 2)),
      done: () => button(caster.preparation, 'Chiudi il Compendium').tap(),
    },
    {
      name: 'acquisto',
      page: caster.page,
      before: chooseFunds,
      measurement: index => ({
        target: button(caster.page, `${index % 2 ? 'Rimuovi' : 'Aggiungi'} Vetrino da mappa`),
        path: preview(caster), feedback: ['.shop-quantity input', 'present', !Boolean(index % 2)],
      }),
    },
    {
      name: 'quantita',
      page: caster.page,
      before: async () => {
        await chooseFunds();
        if (await field(caster.page, 'Quantità di Vetrino da mappa').count() === 0) {
          await button(caster.page, 'Aggiungi Vetrino da mappa').tap();
          await waiting(caster.page);
        }
      },
      measurement: index => {
        const value = index % 2 ? '1' : '2';
        const target = field(caster.page, 'Quantità di Vetrino da mappa');
        return {
          target, path: preview(caster), event: 'change', feedback: [null, 'value', value],
          run: async () => { await target.fill(value); await target.press('Tab'); },
        };
      },
    },
    {
      name: 'salvataggio',
      page: caster.page,
      before: async () => {
        await ensureOpen(caster);
        await step(caster.page, 'Equipaggiamento e acquisti');
      },
      measurement: async index => {
        await step(caster.page, index % 2 ? 'Equipaggiamento e acquisti' : 'Identità e profilo');
        return {
          target: button(caster.page, 'Salva bozza'), path: caster.draftPath, method: 'PUT',
          feedback: ['[data-builder-writing]', 'present', true],
          confirmation: [notice, 'text', 'Bozza salvata.'], fallback: true,
        };
      },
    },
    {
      name: 'cambio-classe',
      page: martial.page,
      before: async () => {
        await ensureOpen(martial);
        await step(martial.page, 'Classe');
        await radio(martial.page, lamplighter)
          .or(initialClass.locator(`option[value="${entryKey(ref(content.lamplighter))}"]`))
          .waitFor({ state: 'attached' });
      },
      measurement: async index => {
        if (await radio(martial.page, lamplighter).count()) {
          return controlMeasurement(radio(martial.page, index % 2 ? lamplighter : sounder), preview(martial));
        }
        const target = initialClass;
        const value = entryKey(ref(index % 2 ? content.lamplighter : content.sounder));
        return { target, path: preview(martial), event: 'change', feedback: [null, 'value', value],
          run: () => target.selectOption(value) };
      },
      done: async () => {
        const current = radio(martial.page, lamplighter);
        if (await current.count()) {
          if (!await current.isChecked()) await tapLabel(current);
        } else {
          await initialClass.selectOption(entryKey(ref(content.lamplighter)));
        }
        await waiting(martial.page);
      },
    },
    {
      name: 'competenza',
      page: martial.page,
      before: async () => {
        await ensureOpen(martial);
        await step(martial.page, 'Competenze e lingue');
      },
      measurement: index => controlMeasurement(
        martial.page.getByRole('checkbox', { name: 'Sondaggi', exact: true }), preview(martial), !Boolean(index % 2),
      ),
    },
    {
      name: 'attivazione',
      trials: activations,
      warmup: 0,
      get page() { return activation.page; },
      before: async () => {
        const page = await environment.challenger.context.newPage();
        await networkRtt(environment.challenger.context, page, rttMs);
        activation = { page };
      },
      measurement: async index => {
        const { page } = activation;
        const draft = await readyToActivate(environment, index);
        const activatePath = `/api/v1${path}/builder/drafts/${draft.id}/activate`;
        await roster(page, campaignName);
        await button(page, `Riprendi bozza ${draft.name}`).tap();
        const target = button(page, 'Attiva personaggio');
        return {
          target, path: activatePath, status: 201,
          feedback: ['[data-builder-writing]', 'present', true],
          confirmation: ['[data-builder-editor]', 'present', false], fallback: true,
          run: async () => {
            const [response] = await Promise.all([
              page.waitForResponse(response => response.request().method() === 'POST'
                && new URL(response.url()).pathname === activatePath),
              target.tap(),
            ]);
            assert.equal(response.status(), 201);
            activeSheet = await response.json();
          },
        };
      },
      after: async () => {
        if (activations === 1) return;
        // Free the test player's slot through the same lifecycle API as the game.
        const { dm } = environment;
        const endpoint = `${path}/characters/${activeSheet.id}/death`;
        const { value: pending } = await dm.request(endpoint, {
          method: 'POST', body: { action: 'declare', revision: activeSheet.revision },
        });
        const { value: archived } = await dm.request(endpoint, {
          method: 'POST', body: { action: 'finalize', revision: pending.revision },
        });
        assert.equal(archived.status, 'archived');
      },
    },
  ];
  return { profile: 'synthetic', actions };
}
