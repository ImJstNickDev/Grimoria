import assert from 'node:assert/strict';
import { campaignName, content, createDraft, saveDraft, standardScores } from './support.mjs';

const packId = 'qa.builder-equipment';
const source = 'builder-equipment';
const armor = 'armor.builder-equipment.folio';
const shield = 'shield.builder-equipment.cover';
const stale = 'armor.builder-equipment.spare';
const background = 'background.builder-equipment.bookbinder';

function entry(id, kind, name, data, visibility = 'public') {
  const translation = { name, description: 'Una voce sintetica per la prova dell’equipaggiamento.' };
  return {
    id, kind, source, revision: 1, visibility, data,
    translations: { en: translation, it: translation },
    relations: [],
  };
}

const pack = {
  manifest: {
    schemaVersion: 1, id: packId, name: 'Dotazione sintetica', version: '1.0.0',
    sources: [{ id: source, name: 'Dotazione sintetica', edition: '2024', family: 'builder-equipment' }],
    languages: ['en', 'it'], dependencies: [],
  },
  entries: [
    entry(armor, 'armor', 'Corazza di cartone', { armorClass: 13 }),
    entry(shield, 'shield', 'Scudo di copertina', { armorBonus: 2 }, 'dm'),
    entry(stale, 'armor', 'Corazza di riserva', { armorClass: 11 }),
    entry(background, 'background', 'Rilegatore', {
      originAbilityIncreases: 'none', equipment: [{ target: armor }, { target: shield }],
    }),
    ...Array.from({ length: 200 }, (_, index) => entry(`armor.builder-equipment.a${index}`,
      'armor', `Corazza sintetica ${index}`, { armorClass: 12 })),
    ...Array.from({ length: 200 }, (_, index) => entry(`shield.builder-equipment.s${index}`,
      'shield', `Scudo sintetico ${index}`, { armorBonus: 1 })),
  ],
};

const button = (parent, name) => parent.getByRole('button', { name, exact: typeof name === 'string' });
const heading = (page, name) => page.getByRole('heading', { name, exact: true });
const packRef = entryId => ({ packId, packVersion: '1.0.0', entryId, revision: 1 });

async function openDraft(page, name) {
  await page.goto('/');
  await button(page, new RegExp(campaignName, 'u')).click();
  const nav = page.getByRole('navigation', { name: 'Navigazione campagna' });
  await button(nav, 'Personaggi').click();
  await button(page, `Riprendi bozza ${name}`).click();
}

export async function catalogLoadingJourney({ dm, owner, path, player, ref, releases }, diagnostic) {
  const { value: { releaseId } } = await owner('/admin/catalog/install', { method: 'POST', body: pack });
  const original = Object.values(releases);
  const lock = `${path}/catalog/lock`;
  const catalog = `${path}/catalog/entries/`;
  await dm.request(lock, { method: 'PUT', body: { ruleset: '2024', releaseIds: [...original, releaseId], expectedReleaseIds: original } });
  const reveal = `${catalog}${shield}/revelations/${player.id}?releaseId=${releaseId}`;
  await dm.request(reveal, { method: 'PUT', body: {}, status: 204 });
  const page = await player.context.newPage();
  page.setDefaultTimeout(10_000);

  try {
    const kinds = [];
    const details = [];
    page.on('request', request => {
      const { pathname, searchParams } = new URL(request.url());
      if (pathname === `/api/v1${path}/builder/catalog` && !searchParams.has('purchasable')) {
        kinds.push(searchParams.get('kind') ?? 'verifica');
      } else if (pathname.startsWith(`/api/v1${catalog}`)) {
        const id = pathname.split('/').at(-1);
        if ([armor, shield, stale].includes(id)) details.push([id, Object.fromEntries(searchParams)]);
      }
    });
    const empty = await saveDraft(player, path, await createDraft(player, path, { mode: 'guided' }), { name: 'Confronto richieste iniziali' });
    await openDraft(page, empty.name);
    await heading(page, 'Specie').waitFor();
    await page.getByRole('radio', { name: 'Gente delle vele', exact: true }).waitFor({ state: 'attached' });
    await page.getByText('Caricamento delle opzioni…', { exact: true }).waitFor({ state: 'hidden' });
    diagnostic(`Richieste del catalogo nella tappa Specie (${kinds.length}): ${kinds.join(', ')}`);
    assert.deepEqual(kinds.toSorted(), ['background', 'class', 'species', 'verifica']);
    assert.deepEqual(details, []);

    const draft = await saveDraft(player, path, await createDraft(player, path, { mode: 'guided' }), {
      name: 'Dotazione a riferimenti puntuali', wizardStep: 'profile',
      build: {
        species: ref(content.saltfolk), background: packRef(background), classes: [ref(content.sounder)],
        abilities: { method: 'standard-array', scores: standardScores }, choices: {},
        equipped: [packRef(armor), packRef(shield), packRef(stale)],
      },
    });
    await openDraft(page, draft.name);
    await heading(page, 'Identità e profilo').waitFor();
    await page.getByText('Riepilogo del personaggio', { exact: true }).click();
    await page.getByText('Competenze, risorse e concessioni', { exact: true }).click();
    await page.getByText('Corazza di cartone', { exact: true }).waitFor();
    await page.getByText('Scudo di copertina', { exact: true }).waitFor();

    await button(page.getByRole('navigation', { name: 'Navigazione della creazione guidata' }), 'Indietro').click();
    await heading(page, 'Equipaggiamento e acquisti').waitFor();
    for (const name of ['Corazza di cartone', 'Scudo di copertina']) {
      assert.equal(await page.getByRole('checkbox', { name: `Equipaggia ${name}`, exact: true }).isChecked(), true);
    }
    await page.getByText('Corazza di riserva · da rimuovere', { exact: true }).waitFor();
    assert.deepEqual(details.map(([id, params]) => [id, params.packId, params.packVersion, params.revision]).toSorted(),
      [armor, shield, stale].sort().map(id => [id, packId, '1.0.0', '1']));

    const draftUrl = `/api/v1${path}/builder/drafts/${draft.id}`;
    const refreshed = page.waitForResponse(response => new URL(response.url()).pathname === draftUrl);
    await dm.request(reveal, { method: 'DELETE', status: 204 });
    assert.equal((await refreshed).status(), 200);
    await page.getByRole('checkbox', { name: 'Equipaggia Scudo di copertina', exact: true }).waitFor({ state: 'detached' });
    await page.getByText('Voce del Compendium · da rimuovere', { exact: true }).waitFor();
    assert.equal(await page.getByText('Scudo di copertina', { exact: true }).count(), 0);
    assert.equal(await page.getByRole('checkbox', { name: 'Equipaggia Corazza di cartone', exact: true }).isChecked(), true);
  } finally {
    await page.close();
    await dm.request(lock, { method: 'PUT', body: { ruleset: '2024', releaseIds: original, expectedReleaseIds: [...original, releaseId] } });
  }
}
