import { writeFile } from 'node:fs/promises';
import { chromium } from 'playwright-core';
import { provision, seedReleasedDrafts, seedV042Draft } from './support.mjs';

const browser = await chromium.launch({ executablePath: process.env.GRIMORIA_BUILDER_BROWSER });
try {
  const [output, version] = process.argv.slice(2);
  const environment = await provision(browser, { legacyOnly: version === '0.4.0', published: true });
  const { path, releases, legacy, oldDraft } = environment;
  const releasedDrafts = version === '0.4.1' ? await seedReleasedDrafts(environment) : environment.releasedDrafts;
  const v042Draft = version === '0.4.2' ? await seedV042Draft(environment) : undefined;
  await writeFile(output, JSON.stringify({ path, releases, legacy, oldDraft, releasedDrafts, v042Draft }));
} finally {
  await browser.close();
}
