import { writeFile } from 'node:fs/promises';
import { chromium } from 'playwright-core';
import { provision } from './support.mjs';

const browser = await chromium.launch({ executablePath: process.env.GRIMORIA_BUILDER_BROWSER });
try {
  const { path, releases, legacy, oldDraft } = await provision(browser, { legacyOnly: true });
  await writeFile(process.argv[2], JSON.stringify({ path, releases, legacy, oldDraft }));
} finally {
  await browser.close();
}
