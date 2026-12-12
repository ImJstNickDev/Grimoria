import assert from 'node:assert/strict';
import { mkdir, writeFile } from 'node:fs/promises';
import { join } from 'node:path';

const profile = {version: 1, stat: 'hpMaximum', restoration: 'long', minimum: 22, minimumAmount: 4, maximumAmount: 24};
const viewports = [
  {width: 1280, height: 800, mobile: false},
  {width: 320, height: 720, mobile: true},
];
const themes = [['Shadowfell', 'dark'], ['Celestia', 'light']];
const button = (parent, name) => parent.getByRole('button', {name, exact: true});

async function focused(locator) {
  const element = await locator.elementHandle();
  try {
    await locator.page().waitForFunction(node => document.activeElement === node, element);
  } finally {
    await element.dispose();
  }
}

async function inputBounds(input) {
  assert.equal(await input.getAttribute('min'), '4');
  assert.equal(await input.getAttribute('max'), '24');
  assert.equal(await input.getAttribute('step'), '1');
  assert.equal(await input.getAttribute('type'), 'number');
}

async function rejectInputs(input, submit) {
  for (const [value, flag] of [['3', 'rangeUnderflow'], ['25', 'rangeOverflow'], ['4.5', 'stepMismatch']]) {
    await input.fill(value);
    assert(await input.evaluate((element, reason) => element.validity[reason], flag));
    assert(await submit.isDisabled(), `${value} should disable the effect action`);
    await input.press('Enter');
  }
  await input.fill('');
  assert(await submit.isDisabled(), 'The physical amount must be present');
}

async function inspectLayout(page, dialog, input, output, label, expected) {
  await input.scrollIntoViewIfNeeded();
  await page.evaluate(() => document.fonts.ready);
  const outer = await page.evaluate(() => ({
    theme: document.documentElement.dataset.theme, width: innerWidth, height: innerHeight,
    horizontal: document.documentElement.scrollWidth,
  }));
  assert.equal(outer.theme, expected.theme);
  assert.equal(outer.width, expected.width);
  assert.equal(outer.height, expected.height);
  assert(outer.horizontal <= outer.width + 1, `${label} overflows the viewport`);
  const panel = await dialog.evaluate(element => {
    const box = element.getBoundingClientRect();
    const content = element.querySelector('.drawer-scroll');
    return {left: box.left, right: box.right, client: content.clientWidth, scroll: content.scrollWidth};
  });
  assert(panel.left >= -1 && panel.right <= outer.width + 1 && panel.scroll <= panel.client + 1, `${label} clips the panel`);
  const field = await input.boundingBox();
  assert(field && field.x >= -1 && field.x + field.width <= outer.width + 1
    && field.y >= -1 && field.y + field.height <= outer.height + 1, `${label} clips the amount input`);
  if (output) await page.screenshot({path: join(output, `${label}.png`), animations: 'disabled'});
  return {viewport: outer, panel, field};
}

async function exercise(page, baseURL, fixture, output, name, viewport, theme) {
  const {view, posts, errors, reference} = fixture;
  const layout = {theme, width:viewport.width, height:viewport.height};
  const label = `${name.toLowerCase()}-${viewport.width}x${viewport.height}`;
  const original = JSON.stringify(view);
  await page.goto(baseURL + 'panel');
  const trigger = page.getByRole('button', {name: 'Effetti attivi', exact: true});
  await page.locator('[data-effects-trigger][data-ready]').waitFor();
  await trigger.press('Enter');
  const dialog = page.getByRole('dialog', {name: 'Effetti attivi'});
  await dialog.waitFor();
  const add = button(dialog, 'Applica effetto');
  const cancel = button(dialog, 'Annulla');
  const exit = button(dialog, 'Chiudi effetti');
  await add.waitFor();
  await focused(exit);
  await page.keyboard.press('Shift+Tab');
  await focused(add);
  await page.keyboard.press('Tab');
  await focused(exit);

  async function enterAdd() {
    await add.press('Enter');
    const heading = dialog.getByRole('heading', {name: 'Applica effetto', exact: true});
    await focused(heading);
    const source = dialog.getByRole('combobox', {name: 'Fonte dell’effetto', exact: true});
    await page.keyboard.press('Tab');
    await focused(source);
    await source.selectOption('catalog');
    await dialog.getByRole('combobox', {name: 'Tipo di voce', exact: true}).selectOption('effect');
    await dialog.getByRole('searchbox', {name: 'Cerca nel Compendium', exact: true}).fill('Riduzione di prova');
    await dialog.getByRole('button', {name: /^Riduzione di prova/}).press('Enter');
    await button(dialog, 'Aggiungi modificatore').press('Enter');
    const selector = dialog.getByRole('combobox', {name: 'Tipo di modificatore', exact: true});
    await selector.locator('option[value=restReduction]').waitFor({state: 'attached'});
    await selector.selectOption('restReduction');
    const amount = dialog.getByRole('spinbutton', {name: /^Entità della riduzione osservata.*Da 4 a 24/});
    await amount.waitFor();
    await selector.focus();
    await page.keyboard.press('Tab');
    await focused(amount);
    assert(await amount.evaluate(element => {
      const style = getComputedStyle(element);
      return element.matches(':focus-visible') && style.outlineStyle !== 'none' && parseFloat(style.outlineWidth) > 0;
    }));
    return amount;
  }

  let amount = await enterAdd();
  const insert = button(dialog, 'Inserisci modificatore');
  const apply = button(dialog, 'Conferma applicazione');
  await inputBounds(amount);
  const addition = await inspectLayout(page, dialog, amount, output, `${label}-aggiunta`, layout);
  await rejectInputs(amount, insert);
  await amount.fill('4');
  assert(await insert.isEnabled());
  await page.keyboard.press('Tab');
  await focused(insert);
  await insert.press('Enter');
  assert(await apply.isEnabled());
  await cancel.press('Enter');
  await focused(add);
  assert.equal(posts.length, 0);
  assert.equal(JSON.stringify(view), original);

  amount = await enterAdd();
  await amount.fill('24');
  await insert.press('Enter');
  await apply.press('Enter');
  await add.waitFor();
  assert.equal(posts.length, 1);
  assert.equal(view.revision, 2);
  assert.equal(posts[0].operation.kind, 'apply');
  assert.deepEqual(posts[0].operation.effect.reference, reference);
  assert.deepEqual(posts[0].operation.effect.modifiers, [{kind: 'restReduction', amount: 24}]);
  const stored = JSON.stringify(view);

  const row = dialog.locator('[data-effect-id=guard]');
  const summary = row.locator('summary');
  const correct = button(row, 'Correggi effetto');
  async function enterCorrection() {
    if (!await correct.isVisible()) await summary.press('Enter');
    await correct.press('Enter');
    await focused(dialog.getByRole('heading', {name: 'Correggi effetto', exact: true}));
    const input = dialog.getByRole('spinbutton', {name: /^Correggi l’entità osservata.*Da 4 a 24/});
    await inputBounds(input);
    assert.equal(await input.inputValue(), '24');
    for (let tab = 0; tab < 16 && !await input.evaluate(element => document.activeElement === element); tab++) {
      await page.keyboard.press('Tab');
      assert(await dialog.evaluate(element => element.contains(document.activeElement)));
    }
    await focused(input);
    return input;
  }

  amount = await enterCorrection();
  const save = button(dialog, 'Salva correzione');
  const correction = await inspectLayout(page, dialog, amount, output, `${label}-correzione`, layout);
  await rejectInputs(amount, save);
  await amount.fill('12');
  assert(await save.isEnabled());
  await cancel.press('Enter');
  assert.equal(posts.length, 1);
  assert.equal(JSON.stringify(view), stored);
  await focused(summary);
  amount = await enterCorrection();
  await amount.fill('4');
  await save.press('Enter');
  await add.waitFor();
  assert.equal(posts.length, 2);
  assert.equal(view.revision, 3);
  assert.equal(posts[1].operation.kind, 'correct');
  assert.equal(posts[1].operation.effectId, 'guard');
  assert.equal(posts[1].operation.effect.modifiers[0].amount, 4);
  assert.equal(view.effects.find(effect => effect.id === 'guard').declaredModifiers[0].amount, 4);
  await page.keyboard.press('Escape');
  await dialog.waitFor({state: 'detached'});
  await focused(trigger);
  assert.deepEqual(errors, []);
  return {name, ...viewport, addition, correction, cancelledMutations: 0, acceptedAmounts: [24, 4], writes: posts.length};
}

export async function reductionRangeJourney(browser, baseURL, effectsFixture) {
  const output = process.env.GRIMORIA_QA_OUT;
  if (output) await mkdir(output, {recursive: true, mode: 0o700});
  const cases = [];
  for (const [name, theme] of themes) {
    for (const viewport of viewports) {
      const {width, height, mobile} = viewport;
      const context = await browser.newContext({viewport: {width, height}, isMobile: mobile, hasTouch: mobile,
        locale: 'it-IT', reducedMotion: 'reduce'});
      try {
        const page = await context.newPage();
        page.setDefaultTimeout(12_000);
        page.setDefaultNavigationTimeout(30_000);
        await page.addInitScript(preference => localStorage.setItem('grimoria.theme', preference), theme);
        const fixture = await effectsFixture(page, profile);
        cases.push(await exercise(page, baseURL, fixture, output, name, viewport, theme));
      } finally {
        await context.close();
      }
    }
  }
  if (output) await writeFile(join(output, 'effects-reduction-range.json'), JSON.stringify({cases}, null, 2) + '\n', {flag: 'wx', mode: 0o600});
  console.log(`Riduzione temporanea · ${cases.length} combinazioni tema e viewport, limiti 4–24, annullamento a zero scritture.`);
}
