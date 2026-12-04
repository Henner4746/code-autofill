'use strict';

// PRIVACY.md (linked from Google's OAuth consent screen) and docs/privacy.md (the project website)
// must carry the same text. docs/privacy.md may add Jekyll front matter on top; it has none now.
// Usage: node scripts/check-privacy.js          check, exit 1 on a difference
//        node scripts/check-privacy.js --write  rewrite docs/privacy.md from PRIVACY.md

const fs = require('node:fs');
const path = require('node:path');

const root = path.resolve(__dirname, '..');
const canonical = path.join(root, 'PRIVACY.md');
const mirror = path.join(root, 'docs', 'privacy.md');

const read = (f) => fs.readFileSync(f, 'utf8').replace(/\r\n/g, '\n');
const stripFrontMatter = (s) => s.replace(/^---\n[\s\S]*?\n---\n+/, '');

if (process.argv.includes('--write')) {
  fs.writeFileSync(mirror, read(canonical));
  console.log('docs/privacy.md rewritten from PRIVACY.md');
  process.exit(0);
}

const a = read(canonical);
const b = stripFrontMatter(read(mirror));
if (a !== b) {
  const la = a.split('\n');
  const lb = b.split('\n');
  const i = la.findIndex((line, n) => line !== lb[n]);
  console.error(`PRIVACY.md and docs/privacy.md differ at line ${i + 1} of PRIVACY.md:`);
  console.error(`  PRIVACY.md:      ${la[i]}`);
  console.error(`  docs/privacy.md: ${lb[i]}`);
  console.error('Edit PRIVACY.md, then run: node scripts/check-privacy.js --write');
  process.exit(1);
}
console.log('PRIVACY.md and docs/privacy.md match');
