const { readFileSync, writeFileSync } = require('node:fs');
const { stripTypeScriptTypes } = require('node:module');
const path = require('node:path');

const source = path.join(__dirname, '../../../packages/protocol/src/index.ts');
const output = path.join(__dirname, 'protocol.mjs');
writeFileSync(output, stripTypeScriptTypes(readFileSync(source, 'utf8')));
