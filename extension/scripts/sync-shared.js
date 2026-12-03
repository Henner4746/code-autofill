'use strict';

// Übernimmt die gemeinsamen Teile aus dem Companion in die Erweiterung:
//   companion/src/extract.js   -> extension/lib/extract.js   (in eine IIFE verpackt, setzt self.CAExtract)
//   companion/src/services.json -> extension/lib/services.json
// Aufruf:  node scripts/sync-shared.js          (schreibt die Kopien)
//          node scripts/sync-shared.js --check  (bricht ab, wenn die Kopien veraltet sind – für CI)

const fs = require('node:fs');
const path = require('node:path');

const EXT = path.join(__dirname, '..');
const SRC = path.join(EXT, '..', 'companion', 'src');

function wrappedExtract() {
  const src = fs.readFileSync(path.join(SRC, 'extract.js'), 'utf8').replace(/\r\n/g, '\n');
  return [
    '// GENERIERT aus companion/src/extract.js – nicht von Hand ändern, sondern: node scripts/sync-shared.js',
    '(function (root) {',
    '  const module = { exports: {} };',
    src.trimEnd(),
    '  root.CAExtract = module.exports;',
    "})(typeof self !== 'undefined' ? self : globalThis);",
    "if (typeof module !== 'undefined' && module.exports) module.exports = (typeof self !== 'undefined' ? self : globalThis).CAExtract;",
    '',
  ].join('\n');
}

function servicesCopy() {
  return fs.readFileSync(path.join(SRC, 'services.json'), 'utf8').replace(/\r\n/g, '\n');
}

const targets = [
  { file: path.join(EXT, 'lib', 'extract.js'), content: wrappedExtract() },
  { file: path.join(EXT, 'lib', 'services.json'), content: servicesCopy() },
];

const check = process.argv.includes('--check');
let stale = 0;
for (const t of targets) {
  const current = fs.existsSync(t.file) ? fs.readFileSync(t.file, 'utf8').replace(/\r\n/g, '\n') : null;
  if (current === t.content) continue;
  if (check) {
    console.error(`veraltet: ${path.relative(EXT, t.file)} – bitte "node scripts/sync-shared.js" ausführen`);
    stale++;
  } else {
    fs.mkdirSync(path.dirname(t.file), { recursive: true });
    fs.writeFileSync(t.file, t.content);
    console.log(`aktualisiert: ${path.relative(EXT, t.file)}`);
  }
}
if (check && stale) process.exit(1);
if (check) console.log('gemeinsame Dateien aktuell');
