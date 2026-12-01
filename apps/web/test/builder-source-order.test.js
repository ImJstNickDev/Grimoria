import assert from 'node:assert/strict';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { createServer } from 'vite';

test('catalog book headings preserve one radio group and sort localized names within each book', async () => {
  const vite = await createServer({
    root: fileURLToPath(new URL('../', import.meta.url)),
    configFile: false,
    plugins: [svelte()],
    server: {middlewareMode: true, ws: false, watch: null},
  });
  try {
    const [{default: OriginStep}, {render}] = await Promise.all([
      vite.ssrLoadModule('/src/builder/steps/OriginStep.svelte'),
      vite.ssrLoadModule('svelte/server'),
    ]);
    const card = (source, sourceName, family, edition, id, name) => ({
      source, sourceName, family, edition, name, kind: 'species',
      reference: {packId: 'fixture', packVersion: '1.0.0', entryId: `species.${source}.${id}`, revision: 1},
    });
    const chosen = card('current', 'Ultimo libro', 'phb', '2024', 'b', 'Édera');
    const options = [
      card('alpha', 'Zodiaco', 'zodiac', '2024', 'a', 'Abete'),
      card('zeta', 'Àlbum', 'appendix', '2014', 'a', 'Gesso'),
      card('zeta', 'Àlbum', 'appendix', '2014', 'b', 'Érba'),
      card('current', 'Ultimo libro', 'phb', '2024', 'a', 'Zaffiro'),
      chosen,
    ];
    const markup = render(OriginStep, {props: {
      campaignId: 'fixture', options, input: {classes: [], species: chosen.reference, choices: {}},
      onChange() {}, step: 'species', disabled: false,
    }}).body.replace(/<!--.*?-->/g, '');
    assert.deepEqual(
      [...markup.matchAll(/class="choice-source-heading[^"]*"[^>]*>([^<]+)/gu)].map(match => match[1]),
      ['Ultimo libro · 2024', 'Àlbum · 2014', 'Zodiaco · 2024'],
    );
    assert.deepEqual(
      [...markup.matchAll(/class="choice-name[^"]*"[^>]*>([^<]+)/gu)].map(match => match[1]),
      ['Édera', 'Zaffiro', 'Érba', 'Gesso', 'Abete'],
    );
    const names = [...markup.matchAll(/<input type="radio" name="([^"]+)"/gu)].map(match => match[1]);
    assert.equal(names.length, 5);
    assert.equal(new Set(names).size, 1);
    assert.equal((markup.match(/<input[^>]+\bchecked\b/gu) ?? []).length, 1);
  } finally {
    await vite.close();
  }
});
