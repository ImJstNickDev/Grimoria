import assert from 'node:assert/strict';
import { existsSync, readFileSync } from 'node:fs';
import test from 'node:test';

const stylesheet = new URL('../public/design-tokens.css', import.meta.url);
const shadowfell = { bg: '#17151b', surface: '#201d24', raised: '#2b2630', border: '#443d49',
  ink: '#f4ede2', muted: '#bcb2be', accent: '#dfb883', focus: '#f8d399' };
const surfaces = ['bg', 'surface', 'raised'];
const textColors = ['ink', 'muted', 'accent', 'success', 'error', 'danger', 'warning', 'info',
  'heal', 'damage', 'magic', 'concentration', 'connection', 'realtime'];

function colors(selector) {
  assert.ok(existsSync(stylesheet), 'the standalone palette is available to web and Studio');
  const css = readFileSync(stylesheet, 'utf8');
  const start = css.indexOf(`${selector} {`);
  assert.notEqual(start, -1, `missing ${selector}`);
  const declarations = css.slice(start, css.indexOf('}', start));
  return Object.fromEntries([...declarations.matchAll(/--([\w-]+):\s*(#[\da-f]{6});/gi)]
    .map(([, name, value]) => [name, value.toLowerCase()]));
}

function luminance(color) {
  return color.slice(1).match(/../g).reduce((sum, channel, index) => {
    const srgb = parseInt(channel, 16) / 255;
    const linear = srgb <= 0.04045 ? srgb / 12.92 : ((srgb + 0.055) / 1.055) ** 2.4;
    return sum + linear * [0.2126, 0.7152, 0.0722][index];
  }, 0);
}

function contrast(palette, first, second, minimum) {
  for (const token of [first, second]) assert.ok(palette[token], `missing --${token}`);
  const luminances = [luminance(palette[first]), luminance(palette[second])];
  const ratio = (Math.max(...luminances) + 0.05) / (Math.min(...luminances) + 0.05);
  assert.ok(ratio >= minimum, `--${first} / --${second}: ${ratio.toFixed(2)}:1 < ${minimum}:1`);
}

test('Shadowfell keeps its stable default palette', () => {
  const palette = colors(':root');
  for (const [name, expected] of Object.entries(shadowfell)) assert.equal(palette[name], expected);
});

for (const [theme, selector] of [['Shadowfell', ':root'], ['Celestia', "html[data-theme='light']"]]) {
  test(`${theme} keeps semantic text and controls at AA contrast`, () => {
    const palette = colors(selector);
    for (const surface of surfaces) {
      for (const text of textColors) contrast(palette, text, surface, 4.5);
      for (const indicator of ['focus', 'border-strong', 'selection', 'accent-hover']) {
        contrast(palette, indicator, surface, 3);
      }
    }
    contrast(palette, 'on-accent', 'accent', 4.5);
    contrast(palette, 'on-accent', 'accent-hover', 4.5);
    contrast(palette, 'on-selection', 'selection', 4.5);
  });
}
