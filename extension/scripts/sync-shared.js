'use strict';

// Consistency of the extension with the shared code, without a Rust toolchain (CI "Consistency" job, release).
//
// Since 2.0 the extension holds no copies of the companion's files any more (extract.js, mailauth.js,
// services.json): code extraction, the sender check, the service list and the other rules come from codehop-core,
// compiled to extension/wasm/ by scripts/build-wasm.js. This checks that the committed module is current:
//   - wasm/BUILD.json names the inputs it was built from (hash of codehop-core, codehop-wasm, their Cargo.lock
//     entries, the release profile and companion/src/services.json); they must equal the sources now,
//   - the module and its glue are the files BUILD.json describes,
//   - none of the old generated copies is back in lib/.
// Whether a fresh build gives the same bytes is checked by "node scripts/build-wasm.js --check" (needs Rust).
//
// Usage:  node scripts/sync-shared.js --check   (fails when extension/wasm/ is out of date)
//         node scripts/sync-shared.js           (the same report; rebuild with node scripts/build-wasm.js)

const fs = require('node:fs');
const path = require('node:path');
const crypto = require('node:crypto');
const { inputsHash } = require('./wasm-inputs.js');

const EXT = path.join(__dirname, '..');
const WASM = path.join(EXT, 'wasm');
const OLD_COPIES = ['lib/extract.js', 'lib/mailauth.js', 'lib/services.json', 'lib/pipeline.js', 'lib/origin.js', 'lib/burst.js'];

const problems = [];
let info = null;
try {
  info = JSON.parse(fs.readFileSync(path.join(WASM, 'BUILD.json'), 'utf8'));
} catch (e) {
  problems.push(`extension/wasm/BUILD.json missing or unreadable (${e.message})`);
}
if (info) {
  if (info.inputs !== inputsHash()) {
    problems.push('extension/wasm/ was built from other sources than rust/crates/codehop-core, codehop-wasm, Cargo.lock or services.json now');
  }
  for (const [name, want] of Object.entries(info.files || {})) {
    const file = path.join(WASM, name);
    const buf = fs.existsSync(file) ? fs.readFileSync(file) : null;
    if (!buf || crypto.createHash('sha256').update(buf).digest('hex') !== want.sha256) {
      problems.push(`extension/wasm/${name} is not the file wasm/BUILD.json describes`);
    }
  }
}
for (const f of OLD_COPIES) if (fs.existsSync(path.join(EXT, f))) problems.push(`extension/${f} is back; its rules live in codehop-core`);

for (const p of problems) console.error(`out of date: ${p} - run "node scripts/build-wasm.js"`);
if (problems.length) process.exit(1);
console.log('extension/wasm/ is current with codehop-core');
