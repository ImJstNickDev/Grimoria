import { writeFile } from 'node:fs/promises';
import { chromium } from 'playwright-core';
import { provision, seedReleasedDrafts } from './support.mjs';

const browser = await chromium.launch({ executablePath: process.env.GRIMORIA_BUILDER_BROWSER });
try {
  const [output, version] = process.argv.slice(2);
  const environment = await provision(browser, { legacyOnly: version !== '0.4.1', published: true });
  const { path, releases, legacy, oldDraft } = environment;
  const releasedDrafts = version === '0.4.1' ? await seedReleasedDrafts(environment) : undefined;
  await writeFile(output, JSON.stringify({ path, releases, legacy, oldDraft, releasedDrafts }));
} finally {
  await browser.close();
}
