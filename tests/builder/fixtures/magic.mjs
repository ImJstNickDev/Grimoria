/** The revised private QA selection uses new synthetic releases alongside the legacy fixtures. */
export function addMagicToFixture(name, pack) {
  if (name === 'atlas') {
    pack.manifest.version = '1.1.0';
    const caster = pack.entries.find(entry => entry.id === 'class.atlante.inkstitcher');
    caster.revision++;
    caster.data.spellcasting.castPolicy = {version:1, edition:'2024', ritual:'book', focusTags:[]};
    const spell = pack.entries.find(entry => entry.id === 'spell.atlante.fold');
    spell.revision++;
    Object.assign(spell.data, {
      duration:{kind:'timed', amount:1, unit:'minute'}, concentration:true, ritual:true,
      castFormula:{version:1, kind:'healing', scale:'castLevel', addCastingModifier:false,
        steps:[{at:1, count:1, sides:6}, {at:2, count:2, sides:6}]},
    });
  } else if (name === 'estuary') {
    pack.manifest.version = '1.1.0';
    pack.manifest.dependencies.find(item => item.id === 'qa.atlas').version = '1.1.0';
  }
  return pack;
}
