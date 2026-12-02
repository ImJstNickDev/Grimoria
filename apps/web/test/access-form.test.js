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

test('setup starts with a masked token and no credential fields', () => {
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
  assert.match(form(html), /\bid="setup-token-step"/);
  assert.doesNotMatch(html, /\bautocomplete="(?:username|new-password|current-password)"/);
});

for (const mode of ['register', 'login']) {
  test(`${mode} identifies its username and password in a dedicated POST form`, () => {
    const credentialForm = form(markup(mode));
    const signup = mode === 'register';
    const formName = signup ? 'signup' : 'login';
    const usernameId = `${formName}-username`;
    const passwordId = signup ? 'new-password' : 'current-password';
    assert.match(credentialForm, /\bmethod="post"/i);
    assert.ok(credentialForm.includes(`id="${formName}"`));
    assert.ok(credentialForm.includes(`name="${formName}"`));
    assert.ok(credentialForm.includes(`action="/api/v1/auth/${mode}"`));
    const username = input(credentialForm, usernameId);
    const password = input(credentialForm, passwordId);
    assert.ok(username.includes(`name="${usernameId}"`));
    assert.match(username, /\bautocomplete="username"/);
    assert.ok(password.includes(`name="${passwordId}"`));
    assert.match(password, /\btype="password"/);
    assert.ok(password.includes(`autocomplete="${passwordId}"`));
    const reveal = credentialForm.match(/<button\b[^>]*access-password-toggle[\s\S]*?<\/button>/)?.[0] ?? '';
    assert.match(reveal, /\baria-label="Mostra password"/);
    assert.ok(reveal.includes(`aria-controls="${passwordId}"`));
    assert.match(reveal, /<svg\b[^>]*data-icon="eye"[^>]*>/);
    assert.match(reveal, /<svg\b[^>]*aria-hidden="true"[^>]*>/);
    if (signup) {
      assert.match(password, /\bpasswordrules="minlength: 12; maxlength: 128;"/);
    } else {
      assert.doesNotMatch(password, /\bpasswordrules="/);
    }
    assert.equal(input(credentialForm, 'confirm-password'), '');
    assert.doesNotMatch(username + password, /\bdata-op-ignore/);
  });
}
