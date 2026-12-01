import assert from 'node:assert/strict';
import { after, before, test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { createServer } from 'vite';

let vite;
let AccessForm;
let render;

before(async () => {
  vite = await createServer({
    root: fileURLToPath(new URL('../', import.meta.url)),
    configFile: false,
    plugins: [svelte()],
    server: { middlewareMode: true, ws: false, watch: null },
  });
  ({ default: AccessForm } = await vite.ssrLoadModule('/src/auth/AccessForm.svelte'));
  ({ render } = await vite.ssrLoadModule('svelte/server'));
});

after(() => vite?.close());

function markup(mode) {
  return render(AccessForm, { props: { mode, onAccess() {}, onRefresh() {} } }).body;
}

function form(html) {
  return html.match(/<form\b[\s\S]*?<\/form>/)?.[0] ?? '';
}

function input(html, id) {
  return html.match(new RegExp(`<input\\b[^>]*\\bid="${id}"[^>]*>`))?.[0] ?? '';
}

test('the setup token stays masked and outside the credential form', () => {
  const html = markup('setup');
  const frame = html.match(/<iframe\b[^>]*><\/iframe>/)?.[0] ?? '';
  assert.match(frame, /\bsandbox="allow-same-origin"/);
  assert.match(frame, /\btitle="Inizializzazione dell’istanza"/);
  const template = html.match(/<template>[\s\S]*?<\/template>/)?.[0] ?? '';
  const token = input(template, 'setup-token');
  assert.match(token, /\btype="password"/);
  assert.match(token, /\bautocomplete="one-time-code"/);
  assert.match(token, /\bdata-op-ignore(?:\s|=|>)/);
  assert.doesNotMatch(token, /\bform="/);
  assert.doesNotMatch(form(html), /\bid="setup-token"/);
});

for (const mode of ['setup', 'register', 'login']) {
  test(`${mode} identifies its username and password in a POST form`, () => {
    const credentialForm = form(markup(mode));
    assert.match(credentialForm, /\bmethod="post"/i);
    const username = input(credentialForm, 'access-username');
    const password = input(credentialForm, 'access-password');
    assert.match(username, /\bname="username"/);
    assert.match(username, /\bautocomplete="username"/);
    assert.match(password, /\bname="password"/);
    assert.match(password, /\btype="password"/);
    assert.match(password, new RegExp(`\\bautocomplete="${mode === 'login' ? 'current' : 'new'}-password"`));
    if (mode === 'login') assert.doesNotMatch(password, /\bpasswordrules="/);
    else assert.match(password, /\bpasswordrules="minlength: 12; maxlength: 128;"/);
    assert.doesNotMatch(username + password, /\bdata-op-ignore/);
  });
}
