const { copyFileSync, mkdirSync, readFileSync, writeFileSync } = require('node:fs');
const { stripTypeScriptTypes } = require('node:module');
const path = require('node:path');

const source = path.join(__dirname, '../../../packages/protocol/src/index.ts');
const output = path.join(__dirname, 'protocol.mjs');
writeFileSync(output, stripTypeScriptTypes(readFileSync(source, 'utf8')));

const launcher = path.join(__dirname, '../launcher');
copyFileSync(path.join(__dirname, '../../web/public/design-tokens.css'), path.join(launcher, 'design-tokens.css'));

const fonts = path.join(launcher, 'fonts');
mkdirSync(fonts, { recursive: true });
for (const [family, packageName, faces] of [
  ['dm-sans', '@fontsource-variable/dm-sans', ['dm-sans-latin-wght-normal.woff2', 'dm-sans-latin-ext-wght-normal.woff2']],
  ['marcellus', '@fontsource/marcellus', ['marcellus-latin-400-normal.woff2']],
]) {
  const packageRoot = path.dirname(require.resolve(`${packageName}/package.json`));
  for (const face of faces) {
    copyFileSync(path.join(packageRoot, 'files', face), path.join(fonts, face));
  }
  copyFileSync(path.join(packageRoot, 'LICENSE'), path.join(fonts, `${family}-OFL.txt`));
}
