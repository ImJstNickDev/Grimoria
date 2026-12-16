/* Derived views of an audited snapshot. */
const coverageModel = (() => {
  const levels = ['L0', 'L1', 'L2', 'L3', 'L4'];
  const modes = {
    automatic: 'Automatica', interactive: 'Interattiva', assisted: 'Assistita',
    'manual-uncovered': 'Manuale da coprire', 'not-applicable': 'Non applicabile',
  };
  const reviews = {
    reviewed: 'Riesaminata', consultative: 'Consultiva', unreviewed: 'Da riesaminare', stale: 'Revisione da verificare',
    'inventory-only': 'Inventariata', uncensused: 'Fonte da censire', unverified: 'Fonte da verificare',
  };
  const legacyStatuses = {
    reviewed: 'Raccordata', 'partly-linked': 'Raccordo parziale', unreconciled: 'Da raccordare',
    'out-of-scope': 'Fuori perimetro',
  };
  const families = {
    activation: 'Attivazioni', resources: 'Risorse', conditions: 'Condizioni', movement: 'Movimento',
    rolls: 'Tiri', modifiers: 'Difese e modificatori', durations: 'Durate', acquisition: 'Acquisizioni',
  };
  const kinds = {
    rule: 'Regole fondamentali', spell: 'Incantesimi', condition: 'Condizioni', class: 'Classi',
    subclass: 'Sottoclassi', feat: 'Talenti', feature: 'Privilegi', species: 'Specie', lineage: 'Lignaggi',
    background: 'Background', creature: 'Creature', npc: 'PNG', action: 'Azioni', progression: 'Progressioni',
    resource: 'Risorse', item: 'Oggetti', 'magic-item': 'Oggetti magici', equipment: 'Equipaggiamento',
    armor: 'Armature', weapon: 'Armi', shield: 'Scudi', skill: 'Abilità', proficiency: 'Competenze',
    option: 'Opzioni', trait: 'Tratti', 'damage-type': 'Tipi di danno', currency: 'Valute', lore: 'Antologia',
    setting: 'Ambientazioni', language: 'Lingue', table: 'Tabelle',
  };
  const number = new Intl.NumberFormat('it', {useGrouping: 'always'});
  const percent = new Intl.NumberFormat('it', { style: 'percent', maximumFractionDigits: 2 });
  const decimal = value => number.format(value);
  const fraction = (numerator, denominator) => denominator > 0 ? numerator / denominator : null;
  const formatPercent = value => value == null ? '—' : percent.format(value);
  const normalize = value => String(value).normalize('NFD').replace(/\p{Diacritic}/gu, '')
    .replace(/[’‘]/gu, "'").toLowerCase();
  const compareText = new Intl.Collator('it', { numeric: true, sensitivity: 'base' }).compare;
  const tokens = value => normalize(value).trim().split(/\s+/u).filter(Boolean);
  const keyOf = item => `${item.pack}/${item.entry}`;
  const count = (rows, key) => {
    const totals = new Map();
    for (const row of rows) {
      const value = typeof key === 'function' ? key(row) : row[key];
      totals.set(value, (totals.get(value) ?? 0) + 1);
    }
    return totals;
  };
  const group = (rows, key) => {
    const lists = new Map();
    for (const row of rows) {
      const value = typeof key === 'function' ? key(row) : row[key];
      if (!lists.has(value)) lists.set(value, []);
      lists.get(value).push(row);
    }
    return lists;
  };
  const index = (rows, key = 'id') => new Map(rows.map(row => [typeof key === 'function' ? key(row) : row[key], row]));
  const unique = values => [...new Set(values.filter(value => value != null && value !== ''))].sort(compareText);

  function snapshot(report) {
    const entities = report.entities ?? [];
    const obligations = report.obligations ?? [];
    const packs = report.packs ?? [];
    const proofs = report.proofs ?? [];
    const legacy = report.legacyRegister ?? [];
    const sources = report.sourceReviews ?? [];
    const entityByKey = index(entities, keyOf);
    const obligationById = index(obligations);
    const proofById = index(proofs);
    const packById = index(packs);
    const entityByPack = group(entities, 'pack');
    const obligationsByDomain = group(obligations, 'domain');
    const obligationsByPack = new Map();
    const primitiveUse = new Map();
    for (const obligation of obligations) {
      for (const pack of new Set(obligation.references.map(ref => ref.pack))) {
        if (!obligationsByPack.has(pack)) obligationsByPack.set(pack, []);
        obligationsByPack.get(pack).push(obligation);
      }
      for (const name of new Set(obligation.primitives)) {
        if (!primitiveUse.has(name)) primitiveUse.set(name, []);
        primitiveUse.get(name).push(obligation);
      }
    }
    const sourceByPack = index(sources, 'pack');
    const historicalLinks = new Map();
    for (const row of legacy) {
      for (const id of row.linkedObligations) {
        if (!historicalLinks.has(id)) historicalLinks.set(id, []);
        historicalLinks.get(id).push(row);
      }
    }
    const lexicon = new WeakMap();
    function includesTerm(item, terms) {
      if (!terms.length) return true;
      if (!lexicon.has(item)) {
        const source = item.references?.map(ref => [packById.get(ref.pack)?.name, entityByKey.get(keyOf(ref))?.title,
          entityByKey.get(keyOf(ref))?.edition].filter(Boolean).join(' '));
        const pack = item.pack ? packById.get(item.pack)?.name : null;
        const names = [JSON.stringify(item), pack, ...source ?? []].filter(Boolean).join(' ');
        lexicon.set(item, normalize(names));
      }
      const haystack = lexicon.get(item);
      return terms.every(term => haystack.includes(term));
    }
    return {
      report, entities, obligations, packs, proofs, legacy, sources, entityByKey, obligationById,
      proofById, packById, entityByPack, obligationsByDomain, obligationsByPack, primitiveUse,
      sourceByPack, historicalLinks, includesTerm,
      entityCount: packs.reduce((sum, pack) => sum + pack.entries, 0),
      structuredCount: packs.reduce((sum, pack) => sum + pack.structuredEntries, 0),
      reviewCounts: count(entities, 'status'),
      legacyCounts: count(legacy, 'status'),
      levelCounts: count(obligations, 'level'),
      modeCounts: count(obligations, 'mode'),
    };
  }

  function matchingObligations(model, filters, search = []) {
    const matches = (name, value) => !filters[name] || filters[name] === String(value);
    return model.obligations.filter(row =>
      matches('domain', row.domain) && matches('family', row.family)
      && matches('level', row.level) && matches('mode', row.mode)
      && (!filters.primitive || row.primitives.includes(filters.primitive))
      && (!filters.issue || row.issues.includes(Number(filters.issue)))
      && (!filters.proof || proofStatus(model, row, filters.proof))
      && (!(filters.manual || filters.edition || filters.review || filters.kind || filters.entry) || row.references.some(ref => {
        const entity = model.entityByKey.get(keyOf(ref));
        return matches('manual', ref.pack) && matches('edition', entity?.edition)
          && matches('review', entity?.status) && matches('kind', entity?.kind) && matches('entry', keyOf(ref));
      }))
      && model.includesTerm(row, search));
  }

  function proofStatus(model, row, selection) {
    if (selection === 'qualified') return row.level === 'L4';
    if (selection === 'missing') return row.missingProofs.length > 0;
    return row.level !== 'L4';
  }

  function matchingEntities(model, filters, search) {
    const linkedFilters = ['domain', 'family', 'level', 'mode', 'primitive', 'issue', 'proof'];
    const hasObligationFilters = linkedFilters.some(key => filters[key]);
    const selected = new Set(hasObligationFilters ? matchingObligations(model, filters).map(row => row.id) : []);
    const candidates = filters.manual ? model.entityByPack.get(filters.manual) ?? [] : model.entities;
    return candidates.filter(entity => (!filters.edition || entity.edition === filters.edition)
      && (!filters.review || entity.status === filters.review) && (!filters.kind || entity.kind === filters.kind)
      && (!hasObligationFilters || entity.obligations.some(id => selected.has(id)))
      && (model.includesTerm(entity, search) || [...entity.obligations, ...(entity.representedBy ?? []).map(row => row.obligation)].some(id => {
        const obligation = model.obligationById.get(id);
        return obligation && model.includesTerm(obligation, search);
      })));
  }

  function denominator(model) {
    const declared = model.report.scope.mechanicalDenominator;
    const qualified = (model.levelCounts.get('L4') ?? 0)
      - model.obligations.filter(row => row.level === 'L4' && row.mode === 'not-applicable').length;
    return { declared, qualified, eligible: model.report.scope.eligibleCensusedObligations };
  }

  function compare(current, baseline) {
    const changes = {
      entitiesAdded: [], entitiesUpdated: [], entitiesRemoved: [], obligationsAdded: [],
      obligationsRemoved: [], improved: [], regressed: [], modeChanged: [], obsolete: [],
      packsAdded: [], packsRemoved: [], packsChanged: [], gapsAdded: [], gapsRemoved: [], gapsChanged: [],
      uncoveredAdded: [], uncoveredResolved: [],
    };
    for (const item of current.entities) {
      const earlier = baseline.entityByKey.get(keyOf(item));
      if (!earlier) changes.entitiesAdded.push({after: item});
      else if (earlier.digest !== item.digest) changes.entitiesUpdated.push({before: earlier, after: item});
    }
    for (const item of baseline.entities) {
      if (!current.entityByKey.has(keyOf(item))) changes.entitiesRemoved.push({before: item});
    }
    for (const after of current.obligations) {
      const before = baseline.obligationById.get(after.id);
      if (!before) {
        changes.obligationsAdded.push({after});
        if (after.mode === 'manual-uncovered') changes.uncoveredAdded.push({after});
        continue;
      }
      const step = levels.indexOf(after.level) - levels.indexOf(before.level);
      if (step > 0) changes.improved.push({before, after});
      if (step < 0) changes.regressed.push({before, after});
      if (after.mode !== before.mode) {
        changes.modeChanged.push({before, after});
        if (after.mode === 'manual-uncovered') changes.uncoveredAdded.push({before, after});
        else if (before.mode === 'manual-uncovered' && ['automatic', 'interactive', 'assisted'].includes(after.mode)) {
          changes.uncoveredResolved.push({before, after});
        }
      }
      if (after.missingProofs.length) {
        const oldMissing = new Set(before.missingProofs);
        const oldRequired = new Set(Object.values(before.requirements).flat());
        for (const id of after.missingProofs) {
          const earlier = baseline.proofById.get(id);
          if (earlier?.obligation === before.id && earlier.result === 'passed'
            && oldRequired.has(id) && !oldMissing.has(id)) changes.obsolete.push({id, before, after});
        }
      }
    }
    for (const item of baseline.obligations) {
      if (!current.obligationById.has(item.id)) changes.obligationsRemoved.push({before: item});
    }
    for (const after of current.packs) {
      const before = baseline.packById.get(after.id);
      if (!before) changes.packsAdded.push({after});
      else if (before.sha256 !== after.sha256) changes.packsChanged.push({before, after});
    }
    for (const before of baseline.packs) {
      if (!current.packById.has(before.id)) changes.packsRemoved.push({before});
    }
    const oldGaps = index(baseline.report.scope.sourceGaps, 'source');
    const newGaps = index(current.report.scope.sourceGaps, 'source');
    for (const [id, after] of newGaps) {
      const before = oldGaps.get(id);
      if (!before) changes.gapsAdded.push({after});
      else if (before.status !== after.status || before.reason !== after.reason) changes.gapsChanged.push({before, after});
    }
    for (const [id, before] of oldGaps) if (!newGaps.has(id)) changes.gapsRemoved.push({before});
    return changes;
  }

  return {levels, modes, reviews, legacyStatuses, families, kinds, decimal, fraction, formatPercent,
    compareText, normalize, keyOf, count, group, index, unique, tokens, snapshot, matchingObligations,
    matchingEntities, denominator, compare};
})();
