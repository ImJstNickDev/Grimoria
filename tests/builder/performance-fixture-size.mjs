export function extendAtlas(pack, count) {
  const sources = ['spell.atlante.storm', 'spell.atlante.shore', 'item.atlante.mapglass']
    .map(id => pack.entries.find(entry => entry.id === id));
  const entries = Array.from({ length: count }, (_, index) => {
    const source = sources[index % sources.length];
    const sequence = index + 1;
    return {
      ...source,
      id: `${source.kind}.atlante.qa-scale-${sequence}`,
      translations: {
        en: { ...source.translations.en, name: `Synthetic volume entry ${sequence}` },
        it: { ...source.translations.it, name: `Voce sintetica di carico ${sequence}` },
      },
    };
  });
  return { ...pack, entries: [...pack.entries, ...entries] };
}
