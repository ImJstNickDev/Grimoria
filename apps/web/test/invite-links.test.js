import assert from 'node:assert/strict';
import test from 'node:test';
import { inviteFragment, readInvite } from '../src/auth/invite-links.ts';

test('registration and campaign links keep the token in the URL fragment', () => {
  for (const kind of ['register', 'campaign']) {
    const token = 'example+/=';
    const url = new URL(inviteFragment(kind, token), 'https://grimoria.example/');
    assert.equal(url.search, '');
    assert.deepEqual(readInvite(url.hash), { kind, token });
  }
});

test('rejects ambiguous or unrecognized invite fragments', () => {
  for (const fragment of ['#register=', '#campaign=a&register=b', '#register=a&register=b', '#unknown=a']) {
    assert.equal(readInvite(fragment), undefined);
  }
});
