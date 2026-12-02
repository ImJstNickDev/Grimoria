const assert = require('node:assert/strict');
const { readFileSync } = require('node:fs');
const path = require('node:path');
const { test } = require('node:test');
const { runInNewContext } = require('node:vm');

const launcher = path.join(__dirname, '../launcher');

function boot(getItem) {
  const dataset = {};
  runInNewContext(readFileSync(path.join(launcher, 'appearance.js'), 'utf8'), {
    document: { documentElement: { dataset }, addEventListener() {} },
    localStorage: { getItem },
  });
  return dataset.theme;
}

test('loads the launcher preference synchronously, with a safe default for unavailable or invalid storage', () => {
  assert.equal(boot(() => 'light'), 'light');
  assert.equal(boot(() => 'dark'), 'dark');
  assert.equal(boot(() => null), 'dark');
  assert.equal(boot(() => 'system'), 'dark');
  assert.equal(boot(() => { throw new Error('Storage unavailable'); }), 'dark');
});

test('loads the appearance bootstrap before the shared sheet and launcher styles', () => {
  const html = readFileSync(path.join(launcher, 'index.html'), 'utf8');
  assert.match(html, /<script src="appearance\.js"><\/script>\s+<link rel="stylesheet" href="design-tokens\.css">\s+<link rel="stylesheet" href="launcher\.css">/);
});
