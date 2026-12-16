(() => {
  const {
    levels, modes, reviews, legacyStatuses, families, kinds, decimal, fraction, formatPercent, compareText, normalize,
    keyOf, count, group, unique, tokens, snapshot, matchingObligations, matchingEntities, denominator, compare,
  } = coverageModel;
  const byId = id => document.getElementById(id);
  const reports = JSON.parse(byId('reports').textContent);
  byId('reports').remove();
  const registry = JSON.parse(byId('registry').textContent);
  const outlet = byId('workspace');
  const search = byId('search');
  const snapshotSelect = byId('snapshot');
  const comparisonSelect = byId('comparison');
  const sidebar = byId('sidebar');
  const menu = byId('menu');
  const theme = byId('theme');
  const models = new Map();
  const pairs = new Map();
  const pageSize = 50;
  let active;
  let searchTimer;

  const views = {
    overview: ['Panoramica', 'M3 3h7v7H3z M14 3h7v7h-7z M3 14h7v7H3z M14 14h7v7h-7z'],
    domains: ['Domini', 'M12 2l9 5-9 5-9-5 9-5z M3 12l9 5 9-5 M3 17l9 5 9-5'],
    manuals: ['Manuali e pack', 'M3 5a2 2 0 0 1 2-2h6v17H5a2 2 0 0 0-2 2z M13 3h6a2 2 0 0 1 2 2v17a2 2 0 0 0-2-2h-6z'],
    entities: ['Entità', 'M3 7l9-5 9 5v10l-9 5-9-5z M3 7l9 5 9-5 M12 12v10'],
    obligations: ['Obblighi', 'M7 3h10v18H5V5l2-2z M9 8h5 M9 12h5 M9 16h3'],
    primitives: ['Primitive', 'M8 3v5L4 18a2 2 0 0 0 2 3h12a2 2 0 0 0 2-3L16 8V3 M7 3h10 M7 14h10'],
    gaps: ['Lacune', 'M3 3h7v7H3z M14 3h7v7h-7z M3 14h7v7H3z M14 14h7v7h-7z M15 20l5-5'],
    evidence: ['Evidenze', 'M4 3h16v12l-8 6-8-6z M8 11l3 3 5-5'],
    history: ['Storico', 'M3 12a9 9 0 1 1 2 6 M3 7v5h5 M12 7v6l4 2'],
    origin: ['Provenienza', 'M4 5h16M4 12h16M4 19h16 M8 3v4 M16 10v4 M10 17v4'],
    results: ['Risultati della ricerca', 'M20 20l-5-5 M16 10a6 6 0 1 1-12 0 6 6 0 0 1 12 0'],
  };
  const filterNames = {
    domain: 'Dominio', family: 'Famiglia', level: 'Livello', mode: 'Modalità', manual: 'Manuale',
    edition: 'Edizione', primitive: 'Primitiva', issue: 'Issue', review: 'Stato della revisione',
    kind: 'Tipo di voce', proof: 'Qualifica', entry: 'Voce',
  };
  const proofNames = {qualified: 'Qualificata', missing: 'Prove mancanti', pending: 'Qualifica incompleta'};
  const stageNames = ['Consultabile', 'Strutturato', 'Integrato', 'Eseguibile', 'Qualificato'];
  const gapNames = {
    platform: 'Piattaforma', content: 'Content Pack', integration: 'Integrazione',
    qualification: 'Qualifica', dependency: 'Dipendenze', regression: 'Regressioni e riscontri',
    legacyUnreconciled: 'Raccordo storico',
  };
  const changeNames = {
    entitiesAdded: 'Voci aggiunte', entitiesUpdated: 'Voci aggiornate', entitiesRemoved: 'Voci rimosse',
    obligationsAdded: 'Obblighi aggiunti', obligationsRemoved: 'Obblighi rimossi', improved: 'Livelli avanzati',
    regressed: 'Livelli regrediti', modeChanged: 'Modalità diverse', obsolete: 'Prove da riverificare',
    packsAdded: 'Pack aggiunti', packsRemoved: 'Pack rimossi', packsChanged: 'Pack aggiornati',
    gapsAdded: 'Nuove fonti da verificare', gapsRemoved: 'Fonti uscite dalle lacune', gapsChanged: 'Lacune di fonte aggiornate',
    uncoveredAdded: 'Nuovi obblighi da coprire', uncoveredResolved: 'Obblighi con modalità operativa acquisita',
  };
  const icons = {
    arrow: 'M5 12h14 m-5-5 5 5-5 5', back: 'M19 12H5 m5-5-5 5 5 5',
    sun: 'M12 8a4 4 0 1 0 0 8 4 4 0 0 0 0-8z M12 2v2 m0 16v2 M2 12h2 m16 0h2 M5 5l1.5 1.5 m11 11 1.5 1.5 M5 19l1.5-1.5 m11-11L19 5',
    moon: 'M20 15.5A9 9 0 0 1 8.5 4 9 9 0 1 0 20 15.5z',
  };

  function node(tag, attributes = {}, ...children) {
    const element = document.createElement(tag);
    for (const [name, value] of Object.entries(attributes)) {
      if (value == null || value === false) continue;
      if (name.startsWith('on')) element.addEventListener(name.slice(2), value);
      else element.setAttribute(name, value === true ? '' : value);
    }
    element.append(...children.flat().filter(child => child != null && child !== false));
    return element;
  }

  function icon(path) {
    const namespace = 'http://www.w3.org/2000/svg';
    const svg = document.createElementNS(namespace, 'svg');
    const line = document.createElementNS(namespace, 'path');
    svg.setAttribute('class', 'icon');
    svg.setAttribute('viewBox', '0 0 24 24');
    svg.setAttribute('fill', 'none');
    svg.setAttribute('stroke', 'currentColor');
    svg.setAttribute('stroke-width', '1.65');
    svg.setAttribute('stroke-linecap', 'round');
    svg.setAttribute('stroke-linejoin', 'round');
    svg.setAttribute('aria-hidden', 'true');
    line.setAttribute('d', path);
    svg.append(line);
    return svg;
  }

  const text = (tag, value, css) => node(tag, {class: css}, value);
  const small = value => text('small', value);
  const countOf = (value, singular, plural) => `${decimal(value)} ${value === 1 ? singular : plural}`;
  const code = value => text('code', value);
  const action = (label, event, css = 'action', direction) =>
    node('button', {type: 'button', class: css, onclick: event},
      direction === 'back' ? icon(icons.back) : null, label, direction === 'arrow' ? icon(icons.arrow) : null);
  const pageLink = (label, view, properties = {}, css, direction) =>
    action(label, () => navigate(view, properties), css, direction);
  const labelFor = (lookup, value) => (Object.hasOwn(lookup, value) ? lookup[value] : value) || '—';
  const empty = message => text('p', message, 'empty');
  const issueLink = id => node('a', {href: `https://github.com/ImJstNickDev/Grimoria/issues/${Number(id)}`,
    target: '_blank', rel: 'noopener noreferrer'}, `#${id}`);
  const issueList = issues => node('span', {}, issues.flatMap((id, i) => [i ? ', ' : '', issueLink(id)]));
  const pillLevel = level => node('span', {class: `level-label tone-${level.toLowerCase()}`}, node('span', {class: 'swatch'}), level);
  const list = rows => node('ul', {class: 'inline-list'}, rows.map(row => node('li', {}, row)));
  const factRow = (title, value) => value == null || value === '' || (Array.isArray(value) && !value.length) ? null : [
    text('dt', title),
    node('dd', {}, Array.isArray(value) ? list(value) : value),
  ];
  const facts = rows => node('dl', {class: 'facts'}, rows.flatMap(([label, value]) => factRow(label, value) ?? []));
  const collapse = (label, ...contents) => node('details', {class: 'panel'}, text('summary', label), contents);
  const section = (title, contents, command) =>
    node('section', {class: 'section'}, node('header', {class: 'section-head'}, text('h2', title), command), contents);
  const grid = (...children) => node('div', {class: 'grid'}, children);
  const heading = (title, description) => node('header', {class: 'headline'}, node('div', {}, text('h1', title),
    description ? text('p', description) : null));
  const auditDate = new Intl.DateTimeFormat('it', {dateStyle: 'medium', timeZone: 'UTC'});
  function displayDate(value) {
    if (!value) return '';
    const day = Date.parse(value.slice(0, 10));
    return Number.isFinite(day) ? auditDate.format(day) : value;
  }

  function getModel(position) {
    const current = models.get(position) ?? snapshot(reports[position]);
    models.delete(position);
    models.set(position, current);
    if (models.size > 3) models.delete(models.keys().next().value);
    return current;
  }

  function getComparison() {
    if (active.comparison == null || active.comparison === active.snapshot) return null;
    const key = `${active.comparison}/${active.snapshot}`;
    if (!pairs.has(key)) {
      // Only the active comparison is retained. The difference references existing records.
      pairs.clear();
      pairs.set(key, compare(getModel(active.snapshot), getModel(active.comparison)));
    }
    return pairs.get(key);
  }

  function writeState(properties, push = false) {
    const method = push ? 'pushState' : 'replaceState';
    history[method](properties, '');
    active = properties;
  }

  function navigate(view, properties = {}) {
    clearTimeout(searchTimer);
    writeState({...active, scroll: window.scrollY, filtersOpen: outlet.querySelector('.filter-panels')?.open,
      focused: [...outlet.querySelectorAll('button')].indexOf(document.activeElement)});
    writeState({
      snapshot: active.snapshot, comparison: active.comparison, view, depth: active.depth + 1,
      query: '', filters: {}, filtersOpen: false, page: 0, order: 'source', scroll: 0, ...properties,
    }, true);
    render({filtersOpen: active.filtersOpen});
    closeNavigation();
    window.scrollTo(0, 0);
    focusHeading();
  }

  function update(properties, options = {}) {
    writeState({...active, ...properties});
    render(options);
  }

  function focusHeading() {
    const target = outlet.querySelector('h1');
    if (!target) return;
    target.setAttribute('tabindex', '-1');
    target.focus({preventScroll: true});
  }

  function closeNavigation() {
    sidebar.dataset.open = 'false';
    menu.setAttribute('aria-expanded', 'false');
  }

  function openFilters() {
    const panel = outlet.querySelector('.filter-panels');
    if (panel) panel.open = true;
  }

  function viewChoice(type, value) {
    return navigate(type, {filters: value});
  }

  function meter(segments, total, title, onSelect) {
    return node('div', {class: `bar${total > 0 ? '' : ' unknown'}`, 'aria-hidden': 'true', title},
      segments.filter(segment => segment.value > 0 && total > 0).map(segment => {
        const part = onSelect ? node('button', {class: `segment tone-${segment.tone}`, type: 'button',
          tabindex: '-1', title: segment.name, onclick: () => onSelect(segment.key)}) :
          node('span', {class: `segment tone-${segment.tone}`});
        part.style.setProperty('--size', `${(segment.value / total) * 100}%`);
        return part;
      }));
  }

  function graph(label, value, total, hint, tone = 'l4') {
    const ratio = fraction(value, total);
    return node('figure', {class: 'graph'},
      node('div', {class: 'graph-title'}, text('strong', label), text('b', total == null ? 'Da determinare' : total === 0 ? 'Non applicabile' :
        `${decimal(value)} / ${decimal(total)}`)),
      meter([{value, tone}], total, label),
      text('figcaption', [ratio == null ? '' : `${formatPercent(ratio)} · `, hint].join('')));
  }

  function segments(label, values, category, onSelect, note, suppliedTotal) {
    const items = Object.entries(category).map(([key, name]) => ({key, name, value: values.get(key) ?? 0, tone: key.toLowerCase()}));
    const total = suppliedTotal ?? items.reduce((sum, item) => sum + item.value, 0);
    return node('figure', {class: 'graph'},
      node('div', {class: 'graph-title'}, text('strong', label), text('b', decimal(total))),
      meter(items, total, label, onSelect),
      node('ul', {class: 'legend'}, items.map(item => {
        const swatch = node('span', {class: `swatch tone-${item.tone}`, 'aria-hidden': 'true'});
        const contents = [swatch, item.name, text('b', decimal(item.value))];
        const description = `${item.name}, ${decimal(item.value)} / ${decimal(total)}${total ? `, ${formatPercent(fraction(item.value, total))}` : ''}`;
        return node('li', {}, onSelect && item.value > 0
          ? node('button', {type: 'button', class: 'text-action', title: description,
            'aria-label': description, onclick: () => onSelect(item.key)}, contents)
          : node('span', {class: 'legend-static', title: description, 'aria-label': description}, contents));
      })),
      note ? text('figcaption', note) : null);
  }

  const exactLevels = Object.fromEntries(levels.map(level => [level, level]));
  const entityReviews = Object.fromEntries(['reviewed', 'consultative', 'unreviewed', 'stale'].map(key => [key, reviews[key]]));
  const missingBehavior = rows => rows.filter(row => row.mode === 'manual-uncovered').length;
  const qualified = rows => rows.filter(row => row.level === 'L4' && row.mode !== 'not-applicable').length;

  function distribution(rows, filter = {}) {
    return segments('Livello raggiunto', count(rows, 'level'), exactLevels,
      level => viewChoice('obligations', {...filter, level}), 'Un livello per obbligo censito.');
  }

  function manualOverviewRows(model) {
    const terms = tokens(active.query);
    return model.packs.filter(pack => (!active.filters.manual || pack.id === active.filters.manual)
      && model.includesTerm(pack, terms)).map(pack => {
      const entries = model.entityByPack.get(pack.id) ?? [];
      const counts = count(entries, 'status');
      const reviewed = (counts.get('reviewed') ?? 0) + (counts.get('consultative') ?? 0);
      const obligations = model.obligationsByPack.get(pack.id) ?? [];
      return node('article', {class: 'record-summary'}, node('div', {},
        pageLink(pack.name, 'manuals', {detail: pack.id}, 'line-button', 'arrow'),
        small([`Release ${pack.version}`, unique(entries.map(entry => entry.edition)).join(' / '),
          `${decimal(obligations.length)} obblighi`, `${decimal(missingBehavior(obligations))} lacune`].filter(Boolean).join(' · '))),
      graph('Riesame delle voci', reviewed, entries.length === pack.entries ? pack.entries : null,
        `${decimal(qualified(obligations))} L4 applicabili fra gli obblighi censiti`));
    });
  }

  function domainRows(model, limit) {
    const known = model.report.scope.domains ?? {};
    const names = unique([...model.obligationsByDomain.keys(), ...Object.keys(known)]).sort((a, b) =>
      Number(Object.hasOwn(known, b)) - Number(Object.hasOwn(known, a)) || compareText(a, b));
    return names.slice(0, limit).map(name => {
      const rows = model.obligationsByDomain.get(name) ?? [];
      const scope = known[name];
      return node('article', {class: 'record-summary'}, node('div', {},
        pageLink(name, 'domains', {detail: name}, 'line-button', 'arrow'),
        small(`${countOf(rows.length, 'obbligo censito', 'obblighi censiti')} · ${decimal(missingBehavior(rows))} da coprire`)),
      node('div', {},
        scope?.entryCount != null ? graph('Riesame del dominio', (scope.reviewedEntries ?? 0) + (scope.consultativeEntries ?? 0),
          scope.entryCount, 'Voci riesaminate o confermate consultive', 'l2') : null,
        graph('Parità qualificata', qualified(rows), scope?.mechanicalDenominator,
          `${decimal(qualified(rows))} L4 applicabili fra gli obblighi censiti`)));
    });
  }

  function historicalReviewProgress(report) {
    const progress = report.historicalReviewProgress;
    if (!progress) return null;
    const {total, complete, partial, pending} = progress;
    if (![total, complete, partial, pending].every(n => Number.isSafeInteger(n) && n >= 0)
      || complete + partial + pending !== total) return null;
    return section('Riesame delle fonti operative storiche', [
      graph('Riesame esteso a tutti i domini', complete, total,
        `${decimal(partial)} revisioni parziali · ${decimal(pending)} ancora da verificare`),
      small('Le voci di questa coda avevano già un riscontro nel precedente censimento di Magia e Condizioni.'),
    ]);
  }

  function overview(model) {
    const parity = denominator(model);
    const reviewed = (model.reviewCounts.get('reviewed') ?? 0) + (model.reviewCounts.get('consultative') ?? 0);
    const uncovered = model.modeCounts.get('manual-uncovered') ?? 0;
    const inventoryKnown = model.entityCount === model.entities.length;
    const backlog = model.obligations.filter(row => row.mode === 'manual-uncovered');
    const priorities = [...group(backlog, 'family')].sort((a, b) => b[1].length - a[1].length || compareText(a[0], b[0])).slice(0, 5);
    const historyDiff = getComparison();
    const hero = node('section', {class: 'hero'}, node('div', {},
      text('p', 'Parità regolamentare qualificata', 'label'),
      text('h2', parity.declared === null || parity.declared === undefined ? 'Da determinare' :
        parity.declared === 0 ? 'Non applicabile' : formatPercent(fraction(parity.qualified, parity.declared))),
      text('p', parity.declared == null ? 'Il censimento complessivo è ancora in corso.' :
        parity.declared === 0 ? 'Il perimetro verificato contiene solo voci di consultazione.' :
          `${decimal(parity.qualified)} / ${decimal(parity.declared)} obblighi applicabili qualificati nel corpus.`, 'muted'),
      pageLink('Esplora il censimento', 'entities', {}, 'action primary', 'arrow')),
    node('div', {class: 'completeness'},
      text('h3', model.report.historicalReviewProgress ? 'Voci con un riesame registrato' : 'Riesame del corpus'),
      text('p', inventoryKnown ? `${decimal(reviewed)} / ${decimal(model.entityCount)} voci` : 'Riepilogo del riesame assente', 'muted'),
      meter([{value: reviewed, tone: 'reviewed'}], inventoryKnown ? model.entityCount : null, 'Riesame delle voci'),
      small(inventoryKnown && model.entityCount > 0 ? `${formatPercent(fraction(reviewed, model.entityCount))} · ${decimal(model.entityCount - reviewed)} voci da riesaminare` :
        'Denominatore non disponibile')));
    const numbers = [
      ['Archivi', model.packs.length], ['Obblighi censiti', model.obligations.length],
      ['Applicabili censiti', parity.eligible ?? 0], ['L4 applicabili censiti', parity.qualified],
    ];
    const review = segments('Stato del riesame', model.reviewCounts, entityReviews,
      value => viewChoice('entities', {review: value}), 'Perimetro delle voci nella fotografia.', model.entities.length);
    return [
      heading('Panoramica', [model.report.label, displayDate(model.report.provenance?.date)].filter(Boolean).join(' · ')),
      hero,
      node('div', {class: 'numbers'}, numbers.map(([label, number]) =>
        node('div', {class: 'number'}, text('strong', decimal(number)), text('span', label)))),
      grid(section('Censimento del corpus', [
        review, graph('Voci strutturate', model.structuredCount, model.entityCount, 'Disponibilità dei dati strutturati', 'l1'),
        segments('Raccordo del registro storico', model.legacyCounts, legacyStatuses,
          value => navigate('origin', {tab: 'legacy', legacyStatus: value}), 'Perimetro del registro precedente.'),
      ], pageLink('Manuali', 'manuals', {}, 'text-action', 'arrow')),
      section('Maturità e modalità', [
        distribution(model.obligations),
        segments('Modalità di esecuzione', model.modeCounts, modes, mode => viewChoice('obligations', {mode}),
          'Una modalità per obbligo censito.'),
        graph('Qualificati nel sottoinsieme censito', parity.qualified, parity.eligible, 'Obblighi applicabili già individuati'),
        collapse('Maturità cumulativa', node('div', {class: 'matrices'}, levels.slice(1).map((level, index) => {
          const cumulative = model.obligations.filter(row => levels.indexOf(row.level) >= index + 1).length;
          return graph(level === 'L4' ? 'L4' : `Almeno ${level}`, cumulative, model.obligations.length,
            'Fra tutti gli obblighi censiti', level.toLowerCase());
        }))),
      ], pageLink('Obblighi', 'obligations', {}, 'text-action', 'arrow'))),
      batchReviewProgress(model.report),
      historicalReviewProgress(model.report),
      grid(section('Progresso per dominio', domainRows(model, 6), pageLink('Tutti i domini', 'domains', {}, 'text-action', 'arrow')),
      section('Lacune note', [
        text('p', `${decimal(uncovered)} obblighi con modalità Manuale da coprire.`, 'muted'),
        priorities.length ? list(priorities.map(([family, rows]) => node('div', {},
          pageLink(labelFor(families, family), 'obligations', {filters: {family, mode: 'manual-uncovered'}}, 'line-button'),
          small(`${countOf(rows.length, 'obbligo censito', 'obblighi censiti')}`)))) : null,
      ], pageLink('Esplora le lacune', 'gaps', {}, 'text-action', 'arrow'))),
      historyDiff ? section('Dalla fotografia precedente', [
        text('p', `${getModel(active.comparison).report.label} → ${model.report.label}`),
        list(['entitiesAdded', 'improved', 'regressed'].map(key => `${changeNames[key]} · ${decimal(historyDiff[key].length)}`)),
      ], pageLink('Apri il confronto', 'history', {}, 'text-action', 'arrow')) : null,
    ];
  }

  function filterLabel(model, key, value) {
    const labels = {mode: modes, review: reviews, family: families, kind: kinds, proof: proofNames};
    if (key === 'manual') return model.packById.get(value)?.name ?? value;
    if (key === 'issue') return `#${value}`;
    if (key === 'entry') return model.entityByKey.get(value)?.title ?? value;
    return labelFor(labels[key] ?? {}, value);
  }

  function filterControls(model, scope) {
    const options = {
      domain: [...model.obligationsByDomain.keys()],
      family: unique(model.obligations.map(item => item.family)),
      level: levels,
      mode: Object.keys(modes),
      manual: model.packs.map(pack => pack.id),
      edition: unique(model.entities.map(item => item.edition)),
      primitive: [...model.primitiveUse.keys()],
      issue: unique(model.obligations.flatMap(item => item.issues)),
      review: Object.keys(entityReviews),
      kind: unique(model.entities.map(item => item.kind)),
      proof: Object.keys(proofNames),
    };
    const scopeFields = scope === 'results' ? ['manual', 'edition', 'kind', 'review', 'domain', 'family', 'level', 'mode', 'primitive', 'issue', 'proof']
      : [...(scope === 'entities' ? ['manual', 'edition', 'kind', 'review'] : ['domain', 'family', 'level', 'mode']),
        ...(scope === 'entities' ? ['domain', 'family', 'level', 'mode'] : ['manual', 'edition', 'kind', 'review']),
        'primitive', 'issue', 'proof'];
    const applied = Object.entries(active.filters);
    const chips = node('div', {class: 'chips'}, applied.map(([name, value]) => action(
      `${filterLabel(model, name, value)} ×`, () => {
        const filters = {...active.filters};
        delete filters[name];
        update({filters, page: 0}, {filtersOpen: true});
        outlet.querySelector(`#filter-${name}`)?.focus();
      })), applied.length ? action('Azzera filtri', () => {
      update({filters: {}, page: 0}, {filtersOpen: true});
      outlet.querySelector('.filter-panels summary')?.focus();
    }, 'text-action') : null);
    const fields = scopeFields.map(key => {
      const field = node('select', {id: `filter-${key}`, onchange: event => {
        const value = event.target.value;
        const filters = {...active.filters};
        if (value) filters[key] = value;
        else delete filters[key];
        update({filters, page: 0}, {filtersOpen: true});
        outlet.querySelector(`#filter-${key}`)?.focus();
      }}, node('option', {value: ''}, 'Tutti'), unique(options[key]).map(value =>
        node('option', {value: String(value)}, filterLabel(model, key, value))));
      field.value = active.filters[key] ?? '';
      return node('div', {class: 'filter-field'}, node('label', {for: field.id}, filterNames[key]), field);
    });
    return node('div', {class: 'filters'},
      node('details', {class: 'filter-panels'}, text('summary', applied.length ? `Filtri · ${applied.length} applicati` : 'Filtri'),
        node('div', {class: 'filter-fields'}, fields)),
      chips);
  }

  function paginate(rows, options) {
    const total = rows.length;
    const pages = Math.ceil(total / pageSize);
    const page = Math.min(active.page ?? 0, Math.max(0, pages - 1));
    const offset = pageSize * page;
    const header = options.columns;
    const headerRow = node('tr', {}, header.map(name => node('th', {scope: 'col'}, name)));
    const visibleRows = rows.slice(offset, offset + pageSize).map(item => {
      const [name, ...cells] = options.cells(item);
      return node('tr', {}, node('th', {scope: 'row'}, name), cells.map(cell => node('td', {}, cell)));
    });
    const table = node('div', {class: 'table-scroll', tabindex: '0', role: 'region', 'aria-label': options.name},
      node('table', {}, node('caption', {class: 'sr-only'}, options.name), node('thead', {}, headerRow),
        node('tbody', {}, visibleRows)));
    const pageButton = (label, target, symbol) => node('button', {type: 'button', 'aria-label': label,
      disabled: target < 0 || target >= pages, onclick: () => {
        update({page: target});
        // Keep the keyboard in the pagination controls on the new page.
        const button = outlet.querySelector(`[aria-label="${label}"]:not(:disabled)`) ?? outlet.querySelector('.pages button:not(:disabled)');
        button?.focus({preventScroll: true});
      }}, icon(icons[symbol]));
    const paging = node('nav', {class: 'pages', 'aria-label': 'Paginazione'}, text('span',
      `${decimal(offset + 1)}–${decimal(Math.min(offset + pageSize, total))} di ${decimal(total)}`, 'meta'),
    pageButton('Pagina precedente', page - 1, 'back'), pageButton('Pagina successiva', page + 1, 'arrow'));
    const order = options.order ? node('label', {}, 'Ordina per', node('select', {id: 'order',
      onchange: event => {
        update({order: event.target.value, page: 0});
        byId('order')?.focus({preventScroll: true});
      }},
    node('option', {value: 'source', selected: active.order === 'source'}, 'Inventario'),
    node('option', {value: 'title', selected: active.order === 'title'}, 'Nome'),
    node('option', {value: 'status', selected: active.order === 'status'}, options.order))) : null;
    return [
      node('div', {class: 'list-toolbar'}, text('strong', countOf(total, 'risultato', 'risultati')), order),
      total ? table : empty('Nessun risultato per i criteri selezionati.'),
      pages > 1 ? paging : null,
    ];
  }

  function ordered(rows, value, status) {
    if (active.order === 'source') return rows;
    return [...rows].sort((a, b) => active.order === 'title' ? compareText(value(a), value(b)) :
      compareText(status(a), status(b)) || compareText(value(a), value(b)));
  }

  function entityControl(model, entity, scoped = false) {
    const props = scoped ? {query: active.query, filters: active.filters} : {};
    return pageLink(entity.title, 'entities', {detail: keyOf(entity), ...props}, 'line-button');
  }

  function obligationControl(id, model) {
    return pageLink(model.obligationById.get(id)?.title ?? id, 'obligations', {detail: id}, 'line-button');
  }

  function referenceControl(ref, model) {
    const caption = `${ref.pack}@${ref.version} · ${ref.entry} r${ref.revision}`;
    const entity = model.entityByKey.get(keyOf(ref));
    return entity?.version === ref.version && entity.revision === ref.revision ? node('div', {},
      entityControl(model, entity), small(caption)) : code(caption);
  }

  function entitiesView(model) {
    const entity = model.entityByKey.get(active.detail);
    if (entity) return entityDetail(model, entity);
    const rows = matchingEntities(model, active.filters, tokens(active.query));
    return [
      heading('Entità del corpus', 'Esplora le voci inventariate e il loro stato di riesame.'),
      filterControls(model, 'entities'),
      ...paginate(ordered(rows, row => row.title, row => row.status), {
        name: 'Voci dei manuali', order: 'Stato del riesame',
        columns: ['Voce', 'Manuale ed edizione', 'Riesame', 'Obblighi'],
        cells: item => [
          node('div', {}, entityControl(model, item, true), small(labelFor(kinds, item.kind))),
          node('div', {}, model.packById.get(item.pack)?.name ?? item.pack, small(item.edition)),
          labelFor(reviews, item.status),
          item.obligations.length || item.representedBy?.length ? node('div', {}, item.obligations.length ? decimal(item.obligations.length) : null,
            item.obligations.length ? small(`${decimal(item.obligations.filter(id => model.obligationById.get(id)?.level === 'L4').length)} L4`) : null,
            item.representedBy?.length ? small(`${decimal(item.representedBy.length)} rappresentati`) : null) : '—',
        ],
      }),
    ];
  }

  function batchReviewProgress(report) {
    const progress = report.batchProgress;
    if (progress?.schemaVersion !== 1 || progress.scope !== 'source-review-queue' || !progress.entries) return null;
    const {assigned, accepted, partial, pending, entries} = progress;
    const counts = [assigned, accepted, partial, pending, entries.total, entries.accepted, entries.pending];
    if (counts.some(count => !Number.isSafeInteger(count) || count < 0)
      || assigned > accepted + partial + pending || entries.total !== entries.accepted + entries.pending) return null;
    return section('Lotti di riesame', [
      text('p', active.snapshot === 0 ? 'Coda della fotografia corrente' : 'Coda della fotografia storica', 'muted'),
      facts([
        ['Lotti assegnati', decimal(assigned)], ['Lotti accettati', decimal(accepted)],
        ['Lotti parziali', decimal(partial)], ['Lotti in attesa', decimal(pending)],
        ['Voci accettate nella coda', `${decimal(entries.accepted)} / ${decimal(entries.total)}`],
        ['Voci in attesa nella coda', decimal(entries.pending)],
      ]),
    ]);
  }

  function entityDetail(model, entity) {
    const rows = entity.obligations.map(id => model.obligationById.get(id)).filter(Boolean);
    const pack = model.packById.get(entity.pack);
    return [
      heading(entity.title, `${labelFor(kinds, entity.kind)} · ${pack?.name ?? entity.pack}${entity.edition ? ` · ${entity.edition}` : ''}`),
      grid(section('Stato del riesame', [
        text('p', labelFor(reviews, entity.status)),
        entity.reason ? text('p', entity.reason, 'muted') : null,
        distribution(rows, {entry: keyOf(entity)}),
      ]), section('Identità della voce', [
        facts([
          ['Identificatore', code(entity.entry)], ['Tipo', labelFor(kinds, entity.kind)], ['Edizione', entity.edition],
          ['Release', `${entity.version} · r${entity.revision}`], ['Digest della voce', code(entity.digest)],
        ]),
        pageLink('Apri il manuale', 'manuals', {detail: entity.pack}, 'text-action', 'arrow'),
      ])),
      rows.length || !entity.representedBy?.length ? section('Obblighi collegati', rows.length ? list(rows.map(row => node('div', {},
        obligationControl(row.id, model), small(`${row.level} · ${labelFor(modes, row.mode)}`)))) : empty('Nessun obbligo attribuito alla voce nella fotografia.')) : null,
      entity.representedBy?.length ? section('Obblighi rappresentati', list(entity.representedBy.map(item => node('div', {},
        obligationControl(item.obligation, model), referenceControl(item.reference, model))))) : null,
      grid(section('Segnali meccanici', [
        text('p', 'Screening per famiglia · il riesame della fonte è registrato separatamente.', 'muted'),
        Object.keys(entity.families).length ? facts(Object.entries(entity.families).map(([family, type]) =>
          [labelFor(families, family), type === 'textual' ? 'Rilevato nel testo' : type === 'structured' ? 'Dati strutturati' : type])) : null,
      ]), section('Forme dichiarate', entity.declaredShapes?.length ? list(entity.declaredShapes.map(code)) :
        empty('Nessuna forma dichiarativa registrata.'))),
      entity.history ? section('Confronto della voce', technical(entity.history)) : null,
    ];
  }

  function obligationsView(model) {
    const selected = model.obligationById.get(active.detail);
    if (selected) return obligationDetail(model, selected);
    const rows = matchingObligations(model, active.filters, tokens(active.query));
    return [
      heading('Obblighi meccanici', 'Una riga per comportamento censito. Apri un obbligo per seguire le fonti e i riscontri.'),
      filterControls(model, 'obligations'),
      ...paginate(ordered(rows, row => row.title, row => row.level), {
        name: 'Obblighi censiti', order: 'Livello di maturità',
        columns: ['Obbligo', 'Dominio e famiglia', 'Livello', 'Modalità', 'Issue'],
        cells: item => [
          node('div', {}, obligationControl(item.id, model), small(item.id)),
          node('div', {}, item.domain, small(labelFor(families, item.family))),
          pillLevel(item.level),
          labelFor(modes, item.mode),
          item.issues.length ? issueList(item.issues) : '—',
        ],
      }),
    ];
  }



  function maturityJourney(model, row) {
    const maturity = levels.indexOf(row.level);
    const initial = Math.min(maturity + 1, levels.length - 1);
    const buttons = [];
    const panels = levels.map((level, index) => {
      const required = row.requirements[level] ?? [];
      return node('section', {id: `stage-${level}`, class: 'stage-panel', hidden: index !== initial},
        text('h3', stageNames[index]),
        text('p', `${level} · ${index <= maturity ? 'Raggiunto' : 'Da raggiungere'}`, 'meta'),
        index === 0 ? text('p', 'Presenza della voce e revisione esatta nelle fonti elencate.') : null,
        index === 1 && row.structure ? technical(row.structure) : null,
        required.length ? list(required.map(id => proofControl(model, id, row))) :
          index > 1 ? text('p', 'Nessun requisito di prova dichiarato per questa tappa.', 'muted') : null);
    });
    const steps = node('ol', {class: 'maturity', 'aria-label': 'Livelli di maturità'}, levels.map((level, index) => {
      const button = node('button', {type: 'button', 'aria-pressed': String(index === initial), 'aria-controls': `stage-${level}`,
        'aria-label': `${level}, ${stageNames[index]}, ${index <= maturity ? 'raggiunto' : 'da raggiungere'}`, onclick: () => {
          panels.forEach((stage, position) => {
            stage.hidden = position !== index;
            buttons[position].setAttribute('aria-pressed', String(position === index));
          });
        }}, node('span', {class:'step-name'}, text('strong', level),
          node('span', {'aria-hidden':'true', class:'step-state'}, index <= maturity ? '✓' : '○')),
        text('span', stageNames[index], 'meta'));
      buttons.push(button);
      return node('li', {}, node('div', {class: `step${index <= maturity ? ' passed' : ''}`}, button));
    }));
    return [steps, ...panels];
  }

  function obligationDetail(model, row) {
    const linked = model.historicalLinks.get(row.id) ?? [];
    const regress = getComparison()?.regressed.find(pair => pair.after.id === row.id);
    return [
      heading(row.title, `${row.domain} · ${labelFor(families, row.family)}`),
      facts([
        ['Identificatore', code(row.id)], ['Maturità', pillLevel(row.level)], ['Modalità', labelFor(modes, row.mode)],
        ['Motivazione', row.reason], ['Issue', row.issues.length ? issueList(row.issues) : null],
        ['Confronto', regress ? text('span', `${regress.before.level} → ${regress.after.level}`, 'alert') : null],
      ]),
      section('Percorso di maturità', maturityJourney(model, row)),
      grid(section('Fonti e revisioni', list(row.references.map(ref => referenceControl(ref, model)))),
        section('Primitive', row.primitives.length ? list(row.primitives.map(id =>
          pageLink(id, 'primitives', {detail: id}, 'line-button'))) : empty('Nessuna primitiva dichiarata.'))),
      grid(section('Interazioni', row.interactions.length ? list(row.interactions.map(id => obligationControl(id, model))) :
        empty('Nessuna interazione censita.'), pageLink('Tutti gli obblighi', 'obligations', {}, 'text-action', 'arrow')),
      section('Raccordo storico', linked.length ? list(linked.map(item =>
        pageLink(item.id, 'origin', {tab: 'legacy', detail: item.id}, 'line-button'))) :
        empty('Nessuna voce storica collegata.'))),
      row.missingProofs.length ? section('Prove mancanti', list(row.missingProofs.map(id => proofControl(model, id, row)))) : null,
      row.qualification ? section('Perimetro di qualifica', [technical(row.qualification)]) : null,
    ];
  }

  function domainsView(model) {
    if (!active.detail) return [heading('Domini', 'Confronta i progressi per dominio e apri le famiglie meccaniche.'),
      ...domainRows(model), section('Catalogo per tipo di voce', list([...count(model.entities, 'kind')].sort((a, b) =>
        compareText(labelFor(kinds, a[0]), labelFor(kinds, b[0]))).map(([kind, total]) =>
        node('div', {}, pageLink(labelFor(kinds, kind), 'entities', {filters: {kind}}, 'line-button'),
          small(`${decimal(total)} voci`)))))];
    const domain = active.detail;
    const rows = model.obligationsByDomain.get(domain) ?? [];
    const scope = model.report.scope.domains?.[domain];
    const byFamily = [...group(rows, 'family')].sort((a, b) => compareText(labelFor(families, a[0]), labelFor(families, b[0])));
    const prior = getComparison() ? getModel(active.comparison).obligationsByDomain.get(domain) ?? [] : null;
    return [
      heading(domain, `${countOf(rows.length, 'obbligo censito', 'obblighi censiti')} · ${decimal(qualified(rows))} L4 applicabili`),
      grid(section('Censimento', [
        scope?.entryCount != null ? graph('Riesame delle voci del dominio', (scope.reviewedEntries ?? 0) + (scope.consultativeEntries ?? 0),
          scope.entryCount, 'Voci riesaminate o confermate consultive') : text('p', 'Il riesame delle entità di questo dominio non dispone di un conteggio verificato.', 'muted'),
        graph('Parità qualificata del dominio', qualified(rows), scope?.mechanicalDenominator, 'Obblighi applicabili nel perimetro del dominio'),
      ]),
      section('Maturità e modalità', [
        distribution(rows, {domain}),
        segments('Modalità', count(rows, 'mode'), modes, mode => viewChoice('obligations', {domain, mode}),
          'Nel sottoinsieme censito.'),
      ])),
      section('Famiglie meccaniche', byFamily.map(([family, obligations]) => node('article', {class: 'record-summary'},
        node('div', {}, pageLink(labelFor(families, family), 'obligations', {filters: {domain, family}}, 'line-button', 'arrow'),
          small(`${countOf(obligations.length, 'obbligo', 'obblighi')} · ${decimal(missingBehavior(obligations))} da coprire`)),
        graph('L4 fra gli applicabili censiti', qualified(obligations), obligations.filter(row => row.mode !== 'not-applicable').length, 'Perimetro della famiglia censita'))),
      pageLink('Tutti gli obblighi del dominio', 'obligations', {filters: {domain}}, 'text-action', 'arrow')),
      grid(section('Dipendenze dalle primitive', list(unique(rows.flatMap(row => row.primitives)).map(id => {
        const relevant = rows.filter(row => row.primitives.includes(id));
        return node('div', {}, pageLink(id, 'primitives', {detail: id}, 'line-button'),
          small(`${countOf(relevant.length, 'obbligo', 'obblighi')} · ${decimal(missingBehavior(relevant))} con lacune operative`));
      }))), section('Issue collegate', unique(rows.flatMap(row => row.issues)).length ? issueList(unique(rows.flatMap(row => row.issues))) :
        empty('Nessuna issue collegata nella fotografia.'))),
      prior ? section('Evoluzione storica', facts([
        ['Obblighi censiti', `${decimal(prior.length)} → ${decimal(rows.length)}`],
        ['L4 applicabili', `${decimal(qualified(prior))} → ${decimal(qualified(rows))}`],
        ['Modalità manuale', `${decimal(missingBehavior(prior))} → ${decimal(missingBehavior(rows))}`],
      ])) : null,
    ];
  }

  function manualsView(model) {
    const pack = model.packById.get(active.detail);
    if (!pack) return [heading('Manuali e pack', 'Release, avanzamento del riesame e obblighi censiti per manuale.'),
      ...manualOverviewRows(model)];
    const entries = model.entityByPack.get(pack.id) ?? [];
    const obligations = model.obligationsByPack.get(pack.id) ?? [];
    const provenance = model.sourceByPack.get(pack.id);
    return [
      heading(pack.name, `Release ${pack.version}${entries.length ? ` · Edizioni ${unique(entries.map(row => row.edition)).join(' / ')}` : ''}`),
      node('div', {class: 'action-row'},
        pageLink('Esplora le voci', 'entities', {filters: {manual: pack.id}}, 'action primary', 'arrow'),
        pageLink('Esplora gli obblighi', 'obligations', {filters: {manual: pack.id}}, 'action', 'arrow')),
      grid(section('Riesame delle voci', [
        segments('Stato delle voci', count(entries, 'status'), entityReviews,
          review => viewChoice('entities', {manual: pack.id, review}), 'Perimetro del manuale in questa fotografia.', entries.length),
        graph('Voci strutturate', pack.structuredEntries, pack.entries, 'Voci del pack', 'l1'),
      ]), section('Obblighi censiti', [
        distribution(obligations, {manual: pack.id}),
        graph('L4 fra gli applicabili censiti', qualified(obligations), obligations.filter(item => item.mode !== 'not-applicable').length,
          `${decimal(missingBehavior(obligations))} con modalità Manuale da coprire`),
      ])),
      grid(section('Categorie', list(Object.entries(pack.kinds).sort((a, b) => b[1] - a[1]).map(([kind, total]) =>
        node('div', {}, pageLink(labelFor(kinds, kind), 'entities', {filters: {manual: pack.id, kind}}, 'line-button'),
          small(`${decimal(total)} voci`))))),
      section('Inventario della release', [
        facts([
          ['Identificatore', code(pack.id)], ['Digest SHA-256', code(pack.sha256)], ['Stato della fonte', provenance && labelFor(reviews, provenance.status)],
          ['Motivazione del riesame', provenance?.reason], ['Edizioni', unique(entries.map(row => row.edition)).join(' / ')],
        ]),
        collapse(`Dipendenze · ${decimal(pack.dependencies.length)}`, pack.dependencies.length ? list(pack.dependencies.map(ref =>
          model.packById.has(ref.id) ? pageLink(`${ref.id}@${ref.version}`, 'manuals', {detail: ref.id}, 'text-action') : code(`${ref.id}@${ref.version}`))) :
          text('p', 'Nessuna dipendenza.')),
        collapse('Relazioni per tipo', facts(Object.entries(pack.relations).map(([kind, value]) => [kind, decimal(value)]))),
        collapse(`Varianti e revisioni · ${decimal(pack.variants.length)}`, list(pack.variants.map(ref =>
          node('div', {}, node('span', {}, referenceControl({...ref, pack: pack.id, version: pack.version}, model), ' → ', code(ref.target)))))),
      ])),
    ];
  }

  function registryEntries() {
    const entries = new Map();
    for (const [family, values] of Object.entries(registry.primitives ?? {})) {
      if (Array.isArray(values)) {
        for (const id of values) entries.set(id, {family, supported: true});
      } else {
        for (const [id, operations] of Object.entries(values)) entries.set(id, {family, operations, supported: true});
      }
    }
    for (const [id, issues] of Object.entries(registry.unsupported ?? {})) {
      entries.set(id, {family: 'Estensione', supported: false, issues});
    }
    for (const [id, adapter] of Object.entries(registry.domainAdapters ?? {})) {
      entries.set(id, {family: 'Adattatore', supported: true, adapter});
    }
    return entries;
  }
  const registeredPrimitives = registryEntries();

  function primitivesView(model) {
    const keys = unique([...registeredPrimitives.keys(), ...model.primitiveUse.keys()]);
    const primitiveRows = keys.map(id => {
      const obligations = model.primitiveUse.get(id) ?? [];
      return {id, obligations, declaration: registeredPrimitives.get(id)};
    });
    const blocked = item => missingBehavior(item.obligations);
    const availability = item => item.declaration?.supported === true ? 'Disponibile nel registro' :
      item.declaration?.supported === false ? 'Indisponibile nel registro' : 'Disponibilità da verificare';
    if (active.detail) {
      const item = primitiveRows.find(row => row.id === active.detail);
      if (item) {
        const {id, obligations, declaration} = item;
        return [
          heading(id, availability(item)),
          facts([
            ['Registro incluso nella dashboard', registry.version == null ? null : `v${registry.version}`],
            ['Famiglia del registro', declaration?.family],
            ['Operazioni', declaration?.operations?.map(code)],
            ['Domini', unique(obligations.map(row => row.domain)).join(', ')],
            ['Dipendenze verificate', decimal(obligations.length)],
            ['Obblighi collegati da coprire', decimal(blocked(item))],
            ['Issue', declaration?.issues?.length ? issueList(declaration.issues) : null],
          ]),
          declaration?.adapter ? section('Contratto dell’adattatore', [technical(declaration.adapter)]) : null,
          section('Obblighi collegati', obligations.length ? list(obligations.slice(0, pageSize).map(row =>
            node('div', {}, obligationControl(row.id, model), small(`${row.level} · ${labelFor(modes, row.mode)}`)))) :
            empty('La fotografia non riporta obblighi collegati.'),
          pageLink('Elenco completo', 'obligations', {filters: {primitive: id}}, 'text-action', 'arrow')),
        ];
      }
    }
    const terms = tokens(active.query);
    const displayed = primitiveRows.filter(item => terms.every(term =>
      normalize([item.id, availability(item), item.declaration?.family].join(' ')).includes(term)))
      .sort((a, b) => blocked(b) - blocked(a) || b.obligations.length - a.obligations.length || compareText(a.id, b.id));
    const max = primitiveRows.reduce((total, item) => Math.max(total, item.obligations.length), 0);
    return [
      heading('Primitive', 'L’impatto indica quanti obblighi censiti dichiarano la dipendenza dalla primitiva.'),
      text('p', `Disponibilità dichiarata dal registro incluso nella dashboard${registry.version == null ? '' : ` · v${registry.version}`}. Le barre mantengono la stessa scala durante la ricerca.`, 'note'),
      ...paginate(displayed, {
        name: 'Disponibilità e impatto',
        columns: ['Primitiva', 'Disponibilità', 'Dipendenze verificate', 'Di cui da coprire'],
        cells: item => [
          node('div', {}, pageLink(item.id, 'primitives', {detail: item.id}, 'line-button'), small(item.declaration?.family)),
          availability(item),
          node('div', {}, text('span', decimal(item.obligations.length)),
            meter([{value: item.obligations.length, tone: 'l2'}], max, 'Scala sul maggiore numero di dipendenze nella fotografia')),
          decimal(blocked(item)),
        ],
      }),
    ];
  }

  function gapsView(model) {
    const key = active.detail;
    const backlog = model.report.backlog ?? {};
    const terms = tokens(active.query);
    if (key) {
      const details = model.report.gaps?.filter(item => item.kind === key || item.category === key) ?? [];
      const inferred = {
        qualification: row => ['L2', 'L3'].includes(row.level) && row.mode !== 'not-applicable',
        integration: row => ['L0', 'L1'].includes(row.level) && row.mode !== 'not-applicable',
        platform: row => row.mode === 'manual-uncovered' && row.primitives.some(id => /^(?:visibility|permission|reference)\./u.test(id)),
        regression: row => row.missingProofs.length > 0,
      };
      const affected = inferred[key] ? model.obligations.filter(row => inferred[key](row) && model.includesTerm(row, terms)) : [];
      const references = {
        content: () => list(Object.entries(backlog.content ?? {}).sort((a, b) => b[1] - a[1]).map(([family, value]) =>
          node('div', {}, text('strong', labelFor(families, family)), small(`${decimal(value)} voci candidate dallo screening`)))),
        dependency: () => sourceGaps(model, terms),
        regression: () => [
          text('p', 'I riscontri comprendono revisioni da verificare e prove mancanti. Il confronto storico mostra dove una meccanica ha perso un livello.', 'note'),
          node('div', {class: 'action-row'},
            pageLink('Voci con revisione da verificare', 'entities', {filters: {review: 'stale'}}, 'text-action', 'arrow'),
            pageLink('Confronta fotografie', 'history', {change: 'regressed'}, 'text-action', 'arrow')),
        ],
        legacyUnreconciled: () => pageLink('Registro precedente', 'origin', {tab: 'legacy'}, 'text-action', 'arrow'),
      };
      return [
        heading(labelFor(gapNames, key), 'Lacune e riscontri da completare nella fotografia.'),
        details.length ? section('Riscontri puntuali', details.map(item => collapse(item.title ?? item.id, technical(item)))) : null,
        references[key]?.(),
        affected.length ? section('Obblighi collegati', paginate(affected, {name: 'Obblighi collegati',
          columns: ['Obbligo', 'Dominio', 'Livello', 'Prove mancanti', 'Issue'],
          cells: row => [obligationControl(row.id, model), row.domain, row.level,
            row.missingProofs.length ? decimal(row.missingProofs.length) : '—', issueList(row.issues)],
        })) : null,
      ];
    }
    const knownGaps = model.obligations.filter(row => row.mode === 'manual-uncovered');
    return [
      heading('Lacune', 'Segui gli obblighi da coprire, le prove mancanti e le fonti che richiedono un riesame.'),
      section('Categorie del rapporto', Object.entries(backlog)
        .filter(([category, value]) => typeof value === 'number' || category === 'content')
        .map(([category, value]) => node('article', {class: 'record-summary'},
          node('div', {}, pageLink(labelFor(gapNames, category), 'gaps', {detail: category}, 'line-button', 'arrow'),
            small(category === 'content' ? 'Famiglie candidate dallo screening'
              : category === 'regression' ? 'Riscontri da verificare nella fotografia' : 'Conteggio registrato nella fotografia')),
          typeof value === 'number' ? text('strong', decimal(value)) : text('span', `${decimal(Object.keys(value).length)} famiglie`)))),
      section('Comportamento operativo da coprire', [
        text('p', `${countOf(knownGaps.length, 'obbligo censito', 'obblighi censiti')} con modalità Manuale da coprire.`, 'muted'),
        ...[...group(knownGaps, 'family')].sort((a, b) => b[1].length - a[1].length || compareText(a[0], b[0])).map(([family, rows]) =>
          node('article', {class: 'record-summary'}, node('div', {},
            pageLink(labelFor(families, family), 'obligations', {filters: {family, mode: 'manual-uncovered'}}, 'line-button', 'arrow'),
            small(unique(rows.map(row => row.domain)).join(' · '))), decimal(rows.length))),
      ]),
      section('Fonti da censire o verificare', sourceGaps(model, terms)),
    ];
  }

  function sourceGaps(model, terms) {
    const gaps = model.report.scope.sourceGaps;
    const rows = gaps.filter(row => (!active.sourceStatus || active.sourceStatus === row.status) && model.includesTerm(row, terms));
    const select = node('select', {'aria-label': 'Stato della fonte', onchange: event => {
      update({sourceStatus: event.target.value});
      outlet.querySelector('[aria-label="Stato della fonte"]')?.focus();
    }}, node('option', {value:''}, 'Tutti'), unique(gaps.map(row => row.status)).map(status =>
      node('option', {value: status, selected: status === active.sourceStatus}, labelFor(reviews, status))));
    return node('div', {},
      gaps.length ? node('div', {class:'list-toolbar'}, node('label', {}, 'Stato della fonte', select),
        small(`${decimal(rows.length)} fonti`)) : null,
      rows.length ? list(rows.map(row => node('div', {},
        text('strong', row.source), small(labelFor(reviews, row.status)), text('p', row.reason)))) :
        empty('Nessuna fonte in sospeso per i criteri selezionati.'));
  }

  function externalSourceReview(model, terms) {
    const review = model.report.scope.externalSourceReview;
    if (!review) return [];
    if (review.status === 'stale') return [section('Riesame delle citazioni esterne', [
      text('p', 'Il riesame richiede una prova valida per gli archivi di questa fotografia.'),
    ])];
    const labels = {
      'context-only': 'Citazione di contesto',
      'outside-lock-no-inbound-citation': 'Fonte esterna senza citazioni entranti',
      'optional-external-operation': 'Operazione esterna facoltativa',
      'selected-mechanics-dependency': 'Dipendenza della regola selezionata',
      'selected-reprint-located': 'Ristampa individuata nel corpus',
    };
    const rows = review.sources.filter(row => model.includesTerm([row, labels[row.decision]], terms));
    return [section('Riesame delle citazioni esterne', rows.length ? list(rows.map(row =>
      node('details', {}, node('summary', {}, row.source, small(labels[row.decision])),
        text('p', row.reason), text('p', row.remaining),
        small(`${decimal(row.citationGroups)} gruppi di citazioni`)))) : empty('Nessuna fonte per la ricerca corrente.'))];
  }

  function proofControl(model, id, row, previousProof) {
    const proof = model.proofById.get(id);
    return node('div', {}, pageLink(id, 'evidence', {detail: id, obligation: row?.id, previousProof}, 'line-button'),
      small(proofLabel(model, proof, row, id)));
  }

  function changedProofArchives(model, proof, owner) {
    if (!owner?.missingProofs.includes(proof.id)) return [];
    return unique(owner.references.map(ref => `${ref.pack}@${ref.version}`)).flatMap(archive => {
      const pack = model.packs.find(item => `${item.id}@${item.version}` === archive);
      const actual = proof.archives?.[archive];
      return pack && actual !== pack.sha256 ? [{archive, actual, expected: pack.sha256}] : [];
    });
  }

  function proofLabel(model, proof, row, id) {
    if (!proof) return 'Mancante';
    if (proof.result === 'failed') return 'Non superata';
    if (row?.missingProofs.includes(id)) {
      const archives = changedProofArchives(model, proof, row);
      if (archives.some(archive => archive.actual != null)) return 'Obsoleta · archivio cambiato';
      if (archives.length) return 'Da verificare · digest assente';
      return 'Da verificare · riscontro non valido';
    }
    return 'Registrata · esito positivo';
  }

  function evidenceView(model) {
    const id = active.detail;
    if (id) {
      const proof = model.proofById.get(id);
      const owner = model.obligationById.get(active.obligation ?? proof?.obligation);
      const previous = active.previousProof == null ? null : getModel(active.previousProof);
      const earlier = previous?.proofById.get(id);
      const past = earlier ? section('Riscontro precedente', [
        text('p', previous.report.label),
        pageLink('Apri la prova precedente', 'evidence', {
          snapshot: active.previousProof, comparison: active.snapshot, detail: id, obligation: earlier.obligation,
        }, 'text-action', 'arrow'),
      ]) : null;
      if (!proof) return [heading(id, 'Prova mancante nella fotografia.'), owner ?
        section('Obbligo collegato', obligationControl(owner.id, model)) : null, past];
      const archives = changedProofArchives(model, proof, owner);
      return [
        heading(id, proofLabel(model, proof, owner, id)),
        proof.description ? text('p', proof.description) : null,
        grid(section('Verifica', [
          facts([
            ['Livello', proof.level], ['Esito registrato', proof.result === 'passed' ? 'Superata' : 'Non superata'],
            ['Obbligo', owner ? obligationControl(owner.id, model) : code(proof.obligation)],
            ['Comando', proof.command ? technical(proof.command) : null],
            ['Interazioni dell’obbligo', owner?.interactions.map(linked => obligationControl(linked, model))],
            ['Requisiti', owner ? Object.entries(owner.requirements).filter(([, ids]) => ids.includes(id)).map(([level]) => level) : null],
            ['Motivo', owner?.missingProofs.includes(id) ? 'Il rapporto segnala un requisito di prova assente o non valido per la fonte esatta.' : null],
          ]),
          proof.artifact ? collapse('Riferimento locale registrato', technical(proof.artifact)) : null,
        ]),
        section('Fonti e digest', [
          list(proof.references.map(ref => referenceControl(ref, model))),
          facts(Object.entries(proof.archives ?? {}).map(([source, digest]) => [source, code(digest)])),
        ])),
        archives.length ? section('Archivi da riverificare', list(archives.map(row => node('div', {},
          text('strong', row.archive), facts([['Digest atteso', code(row.expected)],
            ['Digest nella prova', row.actual ? code(row.actual) : 'Assente']]))))) : null,
        past,
      ];
    }
    const required = new Map();
    for (const row of model.obligations) {
      for (const id of row.missingProofs) if (!model.proofById.has(id)) required.set(id, row);
    }
    const rows = [
      ...model.proofs.map(proof => ({id: proof.id, proof, owner: model.obligationById.get(proof.obligation)})),
      ...[...required].map(([id, owner]) => ({id, owner})),
    ].filter(row => model.includesTerm(row, tokens(active.query)));
    return [
      heading('Evidenze', 'Riscontri registrati, mancanti o da verificare per la fonte e la revisione selezionate.'),
      ...paginate(rows, {
        name: 'Evidenze di qualifica',
        columns: ['Prova', 'Livello', 'Obbligo', 'Stato'],
        cells: ({id, proof, owner}) => [
          pageLink(id, 'evidence', {detail: id, obligation: owner?.id}, 'line-button'),
          proof?.level ?? '—', owner ? obligationControl(owner.id, model) : proof?.obligation ?? '—',
          proofLabel(model, proof, owner, id),
        ],
      }),
    ];
  }

  function historyView(model) {
    const changes = getComparison();
    const before = changes ? getModel(active.comparison) : null;
    if (!before) return [heading('Storico', 'Scegli una seconda fotografia dall’intestazione per confrontare corpus, obblighi e prove.'),
      section('Fotografie disponibili', list(reports.map((report, position) => node('div', {},
        node('span', {}, report.label), position === active.snapshot ? small('Selezionata') :
          action('Confronta', () => {
            update({comparison: position, change: undefined, page: 0});
            focusHeading();
          }, 'text-action')))))];
    const currentScope = denominator(model);
    const earlierScope = denominator(before);
    const beforePending = (before.reviewCounts.get('unreviewed') ?? 0) + (before.reviewCounts.get('stale') ?? 0);
    const afterPending = (model.reviewCounts.get('unreviewed') ?? 0) + (model.reviewCounts.get('stale') ?? 0);
    const choice = active.change ?? (changes.regressed.length ? 'regressed' : 'obligationsAdded');
    const rows = changes[choice] ?? [];
    const metrics = [
      ['Voci inventariate', before.entityCount, model.entityCount], ['Voci da riesaminare', beforePending, afterPending],
      ['Obblighi censiti', before.obligations.length, model.obligations.length], ['L4 applicabili', earlierScope.qualified, currentScope.qualified],
      ['Denominatore verificato', earlierScope.declared, currentScope.declared],
    ];
    const select = node('select', {id: 'change-type', onchange: event => {
      update({change: event.target.value, page: 0});
      byId('change-type')?.focus();
    }}, Object.entries(changeNames).map(([id, title]) =>
      node('option', {value: id, selected: choice === id}, `${title} · ${decimal(changes[id].length)}`)));
    const corpusChanged = ['packsAdded', 'packsRemoved', 'packsChanged', 'entitiesAdded', 'entitiesRemoved']
      .some(key => changes[key].length);
    const censusChanged = ['obligationsAdded', 'obligationsRemoved'].some(key => changes[key].length);
    const denominatorChanged = earlierScope.declared !== currentScope.declared;
    return [
      heading('Storico', `${before.report.label} → ${model.report.label}`),
      corpusChanged || censusChanged || denominatorChanged ? node('div', {class: 'note'},
        corpusChanged ? text('p', 'Gli archivi o le voci del corpus sono cambiati. Le variazioni d’inventario sono riportate a parte.') : null,
        censusChanged ? text('p', 'Il censimento è cambiato. Con nuovi obblighi, la percentuale può scendere anche quando aumentano i casi qualificati.') : null,
        denominatorChanged ? text('p', 'Il denominatore verificato è cambiato. Confronta i conteggi e il perimetro delle due fotografie.') : null) : null,
      grid(section('Progressi misurati', facts(metrics.map(([label, old, current]) => [label,
        `${old == null ? 'Indeterminato' : decimal(old)} → ${current == null ? 'Indeterminato' : decimal(current)}`]))),
      section('Variazioni registrate', list(['entitiesAdded', 'entitiesUpdated', 'entitiesRemoved', 'improved', 'regressed', 'obsolete'].map(id =>
        action(`${changeNames[id]} · ${decimal(changes[id].length)}`, () => {
          update({change: id, page: 0});
          byId('change-type').focus();
        }, 'text-action'))))),
      section('Dettaglio del confronto', [
        node('div', {class: 'list-toolbar'}, node('label', {}, 'Tipo di variazione', select)),
        ...paginate(rows, {
          name: changeNames[choice], columns: ['Voce', 'Fotografia precedente', 'Fotografia corrente'],
          cells: pair => historicalCells(model, before, pair),
        }),
      ]),
    ];
  }

  function historicalCells(model, before, change) {
    const item = change.after ?? change.before;
    const older = change.before;
    const newer = change.after;
    const caption = item.title ?? item.name ?? item.source ?? item.id ?? item.entry;
    if (change.id) return [
      proofControl(model, change.id, newer, active.comparison), `Prova utilizzabile · ${older.level}`, `${newer.level} · Da riverificare`,
    ];
    if (item.level) return [
      newer ? obligationControl(newer.id, model) : pageLink(caption, 'obligations', {snapshot: reports.indexOf(before.report), detail: item.id}, 'line-button'),
      older ? `${older.level} · ${labelFor(modes, older.mode)}` : '—',
      newer ? `${older ? `${older.level} → ` : ''}${newer.level} · ${labelFor(modes, newer.mode)}` : '—',
    ];
    if (item.entry) return [
      newer ? entityControl(model, newer) : pageLink(caption, 'entities', {snapshot: reports.indexOf(before.report), detail: keyOf(item)}, 'line-button'),
      older ? `${older.version} r${older.revision} · ${labelFor(reviews, older.status)}` : '—',
      newer ? `${newer.version} r${newer.revision} · ${labelFor(reviews, newer.status)}` : '—',
    ];
    if (item.source) return [caption,
      older ? `${labelFor(reviews, older.status)} · ${older.reason}` : '—',
      newer ? `${labelFor(reviews, newer.status)} · ${newer.reason}` : '—',
    ];
    return [
      newer?.sha256 ? pageLink(caption, 'manuals', {detail: item.id}, 'line-button') : caption,
      older?.version ?? older?.reason ?? '—', newer?.version ?? newer?.reason ?? '—',
    ];
  }

  const metadataNames = {
    artifact: 'Artefatto', archives: 'Archivi', commit: 'Commit', command: 'Comando', date: 'Data',
    dirty: 'Modifiche locali', edition: 'Edizione', expected: 'Risultato atteso', id: 'Identificatore',
    interactions: 'Interazioni', legacyArchives: 'Archivi precedenti', level: 'Livello', path: 'Percorso locale',
    references: 'Riferimenti', revision: 'Revisione', result: 'Esito', runtimeCases: 'Casi operativi',
    schemaVersion: 'Versione dello schema', sha256: 'SHA-256', sourceChecks: 'Verifiche della fonte',
    stateFields: 'Campi di stato', support: 'Supporto', tests: 'Test', version: 'Versione',
  };

  function technical(value) {
    if (value == null) return '—';
    if (Array.isArray(value)) return value.length ? list(value.map(technical)) : '—';
    if (typeof value === 'object') return facts(Object.entries(value).map(([field, item]) =>
      [labelFor(metadataNames, field), technical(item)]));
    if (typeof value === 'boolean') return value ? 'Sì' : 'No';
    return typeof value === 'number' ? decimal(value) : code(value);
  }

  function historicalRegisterSummary(model) {
    const register = model.report.historicalRegisterReconciliation;
    if (!register) return null;
    const {resolutions = {}, sourceGaps = []} = register;
    return section('Disposizione verificata del registro', [
      facts([
        ['Voci raccordate', decimal(register.reconciled)],
        ['Voci fuori perimetro', decimal(register.excluded)],
        ['Parti valutate', decimal(register.atoms)],
        ['Parti collegate a obblighi', decimal(resolutions.mapped ?? 0)],
        ['Operazioni di flusso', decimal(resolutions.workflow ?? 0)],
        ['Riscontri runtime da completare', decimal(resolutions['runtime-gap'] ?? 0)],
        ['Riscontri di fonte da completare', decimal(resolutions['source-gap'] ?? 0)],
        ['Obblighi collegati già qualificati L4', decimal(register.linkedQualifiedObligations)],
      ]),
      sourceGaps.length ? list(sourceGaps.map(gap => node('div', {},
        pageLink(gap.behavior, 'origin', {tab: 'legacy', detail: gap.claim}, 'line-button'),
        text('p', gap.remaining, 'muted')))) : null,
    ]);
  }

  function historicalRegisterDetails(row, model) {
    const reconciliation = row.reconciliation;
    if (!reconciliation) return null;
    const disposition = {
      mapped: 'Collegata a un obbligo', workflow: 'Operazione di flusso',
      'runtime-gap': 'Riscontro runtime da completare', 'source-gap': 'Riscontro di fonte da completare',
      regression: 'Regressione da verificare',
    };
    return section('Parti valutate', [
      text('p', reconciliation.scope),
      text('p', `Stato precedente ${labelFor(legacyStatuses, reconciliation.priorStatus)}.`, 'muted'),
      ...reconciliation.atoms.map(atom => collapse(atom.behavior,
        facts([
          ['Raccordo', labelFor(disposition, atom.resolution)],
          ['Riscontro', atom.correspondence],
          ['Da completare', atom.remaining],
        ]),
        list(atom.linkedObligations.map(id => {
          const obligation = model.obligationById.get(id);
          return node('div', {}, obligationControl(id, model), pillLevel(obligation.level));
        })),
      )),
    ]);
  }

  function originView(model) {
    if (active.tab === 'legacy') {
      const row = model.legacy.find(record => record.id === active.detail);
      if (row) return [
        heading(row.id, labelFor(legacyStatuses, row.status)),
        facts([
          ['Modalità', labelFor(modes, row.mode)], ['Motivazione', row.reason],
          ['Fonti storiche', row.sources?.map(technical)], ['Test', row.tests?.map(technical)],
          ['Test di integrazione', row.integrationTests?.map(technical)],
        ]),
        historicalRegisterDetails(row, model),
        section('Obblighi collegati', row.linkedObligations.length ?
          list(row.linkedObligations.map(id => obligationControl(id, model))) : empty('Nessun obbligo collegato.')),
      ];
      const rows = model.legacy.filter(item => (!active.legacyStatus || item.status === active.legacyStatus)
        && model.includesTerm(item, tokens(active.query)));
      return [
        heading('Registro precedente', `${decimal(model.legacy.length)} voci storiche nella fotografia.`),
        historicalRegisterSummary(model),
        segments('Raccordo', model.legacyCounts, legacyStatuses, legacyStatus => navigate('origin', {tab: 'legacy', legacyStatus})),
        active.legacyStatus ? action('Mostra tutti gli stati', () => update({legacyStatus: undefined, page: 0}), 'text-action') : null,
        ...paginate(rows, {
          name: 'Raccordo del registro', columns: ['Meccanica', 'Raccordo', 'Modalità', 'Obblighi collegati'],
          cells: item => [
            pageLink(item.id, 'origin', {tab: 'legacy', detail: item.id}, 'line-button'),
            labelFor(legacyStatuses, item.status), labelFor(modes, item.mode), decimal(item.linkedObligations.length),
          ],
        }),
      ];
    }
    const {scope, label, provenance, schemaVersion, reconciled} = model.report;
    const dependencies = model.packs.reduce((total, pack) => total + pack.dependencies.length, 0);
    const relations = model.packs.reduce((total, pack) => total + Object.values(pack.relations).reduce((a, b) => a + b, 0), 0);
    const variations = model.packs.reduce((total, pack) => total + pack.variants.length, 0);
    return [
      heading('Provenienza e integrità', 'Identifica la fotografia, le fonti e la provenienza delle evidenze.'),
      grid(section('Fotografia', facts([
        ['Etichetta', label], ['Versione dello schema', decimal(schemaVersion)],
        ['Censimento riconciliato', reconciled ? 'Sì' : 'In corso'],
        ['Denominatore meccanico', scope.mechanicalDenominator == null ? 'Indeterminato' : decimal(scope.mechanicalDenominator)],
        ['Obblighi', decimal(scope.censusedObligations)], ['Applicabili', decimal(scope.eligibleCensusedObligations)],
        ...Object.entries(provenance ?? {}).map(([field, value]) => [labelFor(metadataNames, field), technical(value)]),
      ])), section('Selezione del corpus', [
        facts([
          ['Archivi', decimal(model.packs.length)], ['Voci', decimal(model.entityCount)], ['Dipendenze', decimal(dependencies)],
          ['Relazioni', decimal(relations)], ['Varianti e revisioni collegate', decimal(variations)],
          ['Citazioni di fonti selezionate', decimal(scope.textualCitations?.selectedSource ?? 0)],
          ['Citazioni di fonti esterne', decimal(scope.textualCitations?.externalSource ?? 0)],
        ]),
        pageLink('Inventario delle release', 'manuals', {}, 'text-action', 'arrow'),
      ])),
      section('Stato del riesame delle fonti', list(model.sources.map(source => node('div', {},
        pageLink(model.packById.get(source.pack)?.name ?? source.pack, 'manuals', {detail: source.pack}, 'line-button'),
        small(`${source.version} · ${labelFor(reviews, source.status)}`), text('p', source.reason))))),
      ...externalSourceReview(model, tokens(active.query)),
      section('Fonti da censire o verificare', sourceGaps(model, tokens(active.query))),
      section('Raccordo storico', [
        segments('Stato del raccordo', model.legacyCounts, legacyStatuses, legacyStatus => navigate('origin', {tab: 'legacy', legacyStatus})),
      ], pageLink('Apri il registro precedente', 'origin', {tab: 'legacy'}, 'text-action', 'arrow')),
      section('Riprodurre l’audit', [
        text('p', 'Usa gli indici e le attestazioni della stessa fotografia insieme alla CLI del commit indicato.'),
        text('p', 'Il generatore accetta i rapporti precedenti con --history. Il file HTML contiene le fotografie selezionate.'),
        text('p', code('python scripts/rules_coverage.py --help')),
      ]),
    ];
  }

  function resultsView(model) {
    const terms = tokens(active.query);
    const entities = matchingEntities(model, active.filters, terms);
    const obligations = matchingObligations(model, active.filters, terms);
    const manuals = model.packs.filter(row => (!active.filters.manual || row.id === active.filters.manual) && model.includesTerm(row, terms));
    const legacy = model.legacy.filter(row => model.includesTerm(row, terms));
    const sources = model.report.scope.sourceGaps.filter(row => model.includesTerm(row, terms));
    const proofs = model.proofs.filter(row => model.includesTerm(row, terms));
    const groups = [
      ['Entità', 'entities', entities, row => entityControl(model, row)],
      ['Obblighi', 'obligations', obligations, row => obligationControl(row.id, model)],
      ['Manuali e pack', 'manuals', manuals, row => pageLink(row.name, 'manuals', {detail: row.id}, 'line-button')],
      ['Evidenze', 'evidence', proofs, row => proofControl(model, row.id, model.obligationById.get(row.obligation))],
      ['Registro precedente', 'origin', legacy, row => pageLink(row.id, 'origin', {tab: 'legacy', detail: row.id}, 'line-button'),
        {tab: 'legacy'}],
      ['Fonti da censire', 'gaps', sources, row => node('span', {}, row.source, small(row.reason)), {detail: 'dependency'}],
    ];
    return [
      heading('Risultati della ricerca', active.query ? `Ricerca · ${active.query}` : ''),
      filterControls(model, 'results'),
      text('p', groups.map(([title, , rows]) => `${decimal(rows.length)} ${title.toLowerCase()}`).join(' · '), 'muted'),
      ...(groups.filter(([, , rows]) => rows.length).map(([title, view, rows, item, properties]) => section(title,
        list(rows.slice(0, 5).map(item)), rows.length > 5 ? pageLink(`Tutti i risultati di ${title.toLowerCase()}`, view,
          {query: active.query, filters: active.filters, ...properties}, 'text-action', 'arrow') : null))),
    ];
  }

  function breadcrumbs(model) {
    if (!active.detail && !active.tab && !active.depth) return null;
    const trail = [
      active.depth > 0 ? action('Torna indietro', () => history.back(), 'text-action', 'back') : null,
      active.detail || active.tab ? pageLink(views[active.view][0], active.view, {}, 'text-action') : null,
      active.detail ? text('span', active.view === 'entities' ? model.entityByKey.get(active.detail)?.entry ?? active.detail : active.detail) : null,
    ].filter(Boolean);
    return trail.length ? node('nav', {class: 'breadcrumb', 'aria-label': 'Percorso'}, trail) : null;
  }

  const surfaces = {
    overview, domains: domainsView, manuals: manualsView, entities: entitiesView, obligations: obligationsView,
    primitives: primitivesView, gaps: gapsView, evidence: evidenceView, history: historyView, origin: originView, results: resultsView,
  };
  const navButtons = new Map();
  for (const names of [['overview', 'domains', 'manuals', 'entities'], ['obligations', 'primitives', 'gaps', 'evidence'], ['history', 'origin']]) {
    const nav = node('div', {class: 'nav-group'});
    for (const name of names) {
      const [label, path] = views[name];
      const button = node('button', {type: 'button', onclick: () => navigate(name)}, icon(path), label);
      navButtons.set(name, button);
      nav.append(button);
    }
    byId('navigation').append(nav);
  }

  function render({filtersOpen = outlet.querySelector('.filter-panels')?.open} = {}) {
    const model = getModel(active.snapshot);
    outlet.replaceChildren(...[breadcrumbs(model), ...surfaces[active.view](model)].flat().filter(Boolean));
    for (const [view, button] of navButtons) {
      if (view === active.view) button.setAttribute('aria-current', 'page');
      else button.removeAttribute('aria-current');
    }
    snapshotSelect.value = String(active.snapshot);
    comparisonSelect.value = active.comparison == null ? '' : String(active.comparison);
    for (const option of comparisonSelect.options) option.disabled = option.value === snapshotSelect.value;
    if (search.value !== active.query) search.value = active.query;
    const metadata = model.report.provenance;
    byId('sidebar-origin').textContent = [displayDate(metadata?.date), metadata?.commit?.slice(0, 8)].filter(Boolean).join(' · ');
    const result = outlet.querySelector('.list-toolbar strong');
    byId('notice').textContent = result?.textContent ?? outlet.querySelector('h1')?.textContent ?? '';
    if (filtersOpen) openFilters();
  }

  function searchWithinView() {
    const query = search.value.trim();
    const searchable = ['entities', 'obligations', 'primitives', 'evidence', 'gaps', 'origin', 'results'];
    if (searchable.includes(active.view) && (!active.detail || active.view === 'gaps' || active.view === 'primitives')) {
      update({query, page: 0});
    } else if (query) {
      navigate('results', {query});
      search.focus({preventScroll: true});
    }
  }

  function setTheme(value, persist = false) {
    const light = value === 'light';
    document.documentElement.dataset.theme = light ? 'light' : 'dark';
    theme.replaceChildren(icon(icons[light ? 'sun' : 'moon']), text('span', light ? 'Celestia' : 'Shadowfell'));
    theme.setAttribute('aria-label', `Tema ${light ? 'Celestia' : 'Shadowfell'} · passa a ${light ? 'Shadowfell' : 'Celestia'}`);
    if (persist) {
      try { localStorage.setItem('grimoria.coverage.theme', value); } catch { /* Offline browser policy. */ }
    }
  }

  let savedTheme;
  try { savedTheme = localStorage.getItem('grimoria.coverage.theme'); } catch { /* Offline browser policy. */ }
  setTheme(savedTheme);
  theme.addEventListener('click', () => setTheme(document.documentElement.dataset.theme === 'light' ? 'dark' : 'light', true));
  menu.addEventListener('click', () => {
    const open = menu.getAttribute('aria-expanded') === 'true';
    sidebar.dataset.open = String(!open);
    menu.setAttribute('aria-expanded', String(!open));
    if (!open) (navButtons.get(active.view) ?? navButtons.values().next().value)?.focus();
  });
  document.addEventListener('keydown', event => {
    if (event.key === 'Escape' && menu.getAttribute('aria-expanded') === 'true') {
      closeNavigation();
      menu.focus();
    }
  });

  comparisonSelect.add(new Option('Confronta…', ''));
  reports.forEach((report, index) => {
    snapshotSelect.add(new Option(report.label, index));
    comparisonSelect.add(new Option(report.label, index));
  });
  snapshotSelect.addEventListener('change', () => {
    const snapshot = Number(snapshotSelect.value);
    update({snapshot, page: 0, filters: {}, detail: undefined, comparison: snapshot === active.comparison ? undefined : active.comparison});
  });
  comparisonSelect.addEventListener('change', () => {
    update({comparison: comparisonSelect.value ? Number(comparisonSelect.value) : undefined, page: 0});
  });
  search.addEventListener('input', () => {
    clearTimeout(searchTimer);
    searchTimer = setTimeout(searchWithinView, 150);
  });
  byId('search-form').addEventListener('submit', event => {
    event.preventDefault();
    clearTimeout(searchTimer);
    const query = search.value.trim();
    if (active.view === 'results') update({query, page: 0});
    else if (query) navigate('results', {query});
  });
  window.addEventListener('popstate', event => {
    if (!event.state || !surfaces[event.state.view]) return;
    clearTimeout(searchTimer);
    active = event.state;
    render({filtersOpen: Boolean(active.filtersOpen)});
    const previousControl = outlet.querySelectorAll('button')[active.focused];
    if (previousControl) previousControl.focus({preventScroll: true});
    else focusHeading();
    window.scrollTo(0, active.scroll ?? 0);
  });
  history.scrollRestoration = 'manual';
  writeState({view: 'overview', snapshot: 0, depth: 0, filters: {}, query: '', page: 0, order: 'source', scroll: 0});
  render();
})();
