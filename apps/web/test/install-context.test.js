import assert from 'node:assert/strict';
import test from 'node:test';
import { getInstallContext } from '../src/install-context.ts';

const chrome = {
  userAgent: 'Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 Chrome/158.0.0.0 Safari/537.36',
  vendor: 'Google Inc.',
  maxTouchPoints: 0,
};

test('recognizes the Studio application product token, including prerelease versions', () => {
  assert.equal(getInstallContext({ ...chrome, userAgent: chrome.userAgent + ' GrimoriaStudio/0.1.1-rc.3+build.2' }), 'studio');
  assert.equal(getInstallContext({ ...chrome, userAgent: chrome.userAgent + ' GrimoriaStudio/0.1.1 extra/1' }), 'studio');
});

test('allows an ordinary Chromium browser to wait for its native install signal', () => {
  for (const suffix of ['', ' Electron/45.5.0', ' AnotherGrimoriaStudio/0.1.0', ' GrimoriaStudio/0.1.0/extra']) {
    assert.equal(getInstallContext({ ...chrome, userAgent: chrome.userAgent + suffix }), 'browser');
  }
});

test('shows Home Screen instructions for iPad Safari in desktop mode and Dock instructions for Mac Safari', () => {
  const safari = {
    userAgent: 'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15',
    vendor: 'Apple Computer, Inc.',
    maxTouchPoints: 5,
  };
  assert.equal(getInstallContext(safari), 'home-screen');
  assert.equal(getInstallContext({ ...safari, maxTouchPoints: 0 }), 'safari-dock');
});

test('offers manual instructions for Chrome and Firefox on iOS', () => {
  for (const browser of ['CriOS/158.0.0.0', 'FxiOS/151.0']) {
    const userAgent = 'Mozilla/5.0 (iPhone; CPU iPhone OS 26_0 like Mac OS X) AppleWebKit/605.1.15 ' + browser + ' Mobile/15E148 Safari/605.1.15';
    assert.equal(getInstallContext({ ...chrome, userAgent, maxTouchPoints: 5 }), 'home-screen');
  }
});

test('offers Home Screen instructions for Edge on iOS and iPadOS', () => {
  for (const platform of ['iPhone; CPU iPhone OS 26_0 like Mac OS X', 'Macintosh; Intel Mac OS X 10_15_7']) {
    const userAgent = `Mozilla/5.0 (${platform}) AppleWebKit/605.1.15 (KHTML, like Gecko) EdgiOS/158.0.0.0 Safari/605.1.15`;
    assert.equal(getInstallContext({ ...chrome, userAgent, maxTouchPoints: 5 }), 'home-screen');
  }
});

test('lets Edge on desktop and Android use its native install signal', () => {
  for (const product of ['Edg/158.0.0.0', 'EdgA/158.0.0.0']) {
    assert.equal(getInstallContext({ ...chrome, userAgent: chrome.userAgent + ' ' + product }), 'browser');
  }
});

test('recognizes manual installation in Firefox for Android without assuming it in desktop Firefox', () => {
  const userAgent = 'Mozilla/5.0 (Android 16; Tablet; rv:151.0) Gecko/151.0 Firefox/151.0';
  assert.equal(getInstallContext({ ...chrome, userAgent }), 'firefox-android');
  assert.equal(getInstallContext({ ...chrome, userAgent: userAgent.replace('Android 16; Tablet;', 'X11; Linux x86_64;') }), 'browser');
});
