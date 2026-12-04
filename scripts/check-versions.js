#!/usr/bin/env node
'use strict';

// Checks that every place that carries a release version agrees.
//
// Reference: versionName and versionCode in android/app/build.gradle.kts.
// Compared against it:
//   - extension/manifest.json            "version"
//   - rust/Cargo.toml                    [workspace.package] version (the companion, codehop-core,
//                                        codehop-wasm, codehop-android and codehop-release; each
//                                        workspace member must inherit it)
//   - rust/Cargo.lock                    "version" of every workspace crate
//   - store/fdroid/<app id>.yml          CurrentVersion, CurrentVersionCode
//   - fastlane/metadata/android/*/changelogs/<n>.txt
//                                        highest <n> per locale must equal versionCode
//
// With --expect <version> the reference versionName must also equal <version>.
// A leading "v" is ignored, so a release tag such as v1.2.0 can be passed as is.
// The release workflow uses this to refuse a tag that disagrees with the source.
//
// The script only reads files. Exit code 0 when everything matches, 1 on any
// mismatch or unreadable source, 2 on an internal error or a bad argument.
//
// Usage: node scripts/check-versions.js [--expect <version>]

const fs = require('node:fs');
const path = require('node:path');

const ROOT = path.resolve(__dirname, '..');
const FDROID_YML = 'store/fdroid/click.henrik.codeautofill.yml';
const FASTLANE_DIR = 'fastlane/metadata/android';

function rel(p) {
  return path.relative(ROOT, p).split(path.sep).join('/');
}

function read(relPath) {
  return fs.readFileSync(path.join(ROOT, relPath), 'utf8');
}

function readJson(relPath) {
  return JSON.parse(read(relPath));
}

/** Returns the first capture group of `re` in `text`, or throws with a clear message. */
function match(text, re, what, file) {
  const m = re.exec(text);
  if (!m) throw new Error(`${what} not found in ${file}`);
  return m[1];
}

function collect() {
  const rows = []; // { source, file, field, value }
  const errors = []; // unreadable or malformed sources

  function add(source, file, field, fn) {
    try {
      rows.push({ source, file, field, value: String(fn()) });
    } catch (e) {
      errors.push(`${file}: ${e.message}`);
    }
  }

  // Android (reference)
  const gradleFile = 'android/app/build.gradle.kts';
  let gradle = '';
  try {
    gradle = read(gradleFile);
  } catch (e) {
    errors.push(`${gradleFile}: ${e.message}`);
  }
  add('android', gradleFile, 'versionName', () =>
    match(gradle, /^\s*versionName\s*=\s*"([^"]+)"/m, 'versionName', gradleFile),
  );
  add('android', gradleFile, 'versionCode', () =>
    match(gradle, /^\s*versionCode\s*=\s*(\d+)/m, 'versionCode', gradleFile),
  );

  // Chrome extension
  add('extension', 'extension/manifest.json', 'version', () => {
    const v = readJson('extension/manifest.json').version;
    if (typeof v !== 'string') throw new Error('"version" missing');
    return v;
  });

  // Rust workspace: the companion (codehop-companion.exe) and the libraries of the extension and the app
  const cargoFile = 'rust/Cargo.toml';
  let cargo = '';
  try {
    cargo = read(cargoFile).replace(/\r\n/g, '\n');
  } catch (e) {
    errors.push(`${cargoFile}: ${e.message}`);
  }
  add('rust', cargoFile, '[workspace.package] version', () => {
    const section = match(cargo, /^\[workspace\.package\]\n((?:(?!\[).*\n?)*)/m, '[workspace.package]', cargoFile);
    return match(section, /^version\s*=\s*"([^"]+)"/m, 'version', cargoFile);
  });
  const members = /^members\s*=\s*\[([^\]]*)\]/m.exec(cargo);
  const crates = members ? [...members[1].matchAll(/"([^"]+)"/g)].map((m) => m[1]) : [];
  if (cargo && crates.length === 0) errors.push(`${cargoFile}: [workspace] members not found`);
  const names = [];
  for (const dir of crates) {
    const file = `rust/${dir}/Cargo.toml`;
    let toml;
    try {
      toml = read(file);
    } catch (e) {
      errors.push(`${file}: ${e.message}`);
      continue;
    }
    const name = /^name\s*=\s*"([^"]+)"/m.exec(toml);
    if (name) names.push(name[1]);
    if (!/^version\.workspace\s*=\s*true/m.test(toml)) errors.push(`${file}: must use version.workspace = true`);
  }
  let lock = '';
  try {
    lock = read('rust/Cargo.lock').replace(/\r\n/g, '\n');
  } catch (e) {
    errors.push(`rust/Cargo.lock: ${e.message}`);
  }
  for (const name of lock ? names : []) {
    add('rust', 'rust/Cargo.lock', name, () => {
      const re = new RegExp(`^\\[\\[package\\]\\]\\nname = "${name}"\\nversion = "([^"]+)"`, 'm');
      return match(lock, re, `package ${name}`, 'rust/Cargo.lock');
    });
  }

  // F-Droid metadata
  let yml = '';
  try {
    yml = read(FDROID_YML);
  } catch (e) {
    errors.push(`${FDROID_YML}: ${e.message}`);
  }
  add('fdroid', FDROID_YML, 'CurrentVersion', () =>
    match(yml, /^CurrentVersion:\s*['"]?([^'"\s#]+)['"]?\s*(?:#.*)?$/m, 'CurrentVersion', FDROID_YML),
  );
  add('fdroid', FDROID_YML, 'CurrentVersionCode', () =>
    match(yml, /^CurrentVersionCode:\s*['"]?(\d+)['"]?\s*(?:#.*)?$/m, 'CurrentVersionCode', FDROID_YML),
  );

  // Fastlane changelogs: highest <n>.txt per locale
  const fastlaneAbs = path.join(ROOT, FASTLANE_DIR);
  let locales = [];
  try {
    locales = fs
      .readdirSync(fastlaneAbs, { withFileTypes: true })
      .filter((d) => d.isDirectory())
      .map((d) => d.name)
      .sort();
    if (locales.length === 0) errors.push(`${FASTLANE_DIR}: no locale folders`);
  } catch (e) {
    errors.push(`${FASTLANE_DIR}: ${e.message}`);
  }
  for (const locale of locales) {
    const dir = path.join(fastlaneAbs, locale, 'changelogs');
    add('fastlane', `${rel(dir)}/`, 'highest changelog', () => {
      if (!fs.existsSync(dir)) throw new Error('changelogs folder missing');
      const numbers = fs
        .readdirSync(dir)
        .map((f) => /^(\d+)\.txt$/.exec(f))
        .filter(Boolean)
        .map((m) => Number(m[1]));
      if (numbers.length === 0) throw new Error('no <versionCode>.txt files');
      return Math.max(...numbers);
    });
  }

  return { rows, errors };
}

/** Parses `--expect <v>` or `--expect=<v>`; returns the version without a leading "v", or null. */
function parseExpect(argv) {
  let value = null;
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    if (arg === '--expect') {
      value = argv[++i];
      if (value === undefined || value === '') throw new Error('--expect needs a version, e.g. --expect v1.2.0');
    } else if (arg.startsWith('--expect=')) {
      value = arg.slice('--expect='.length);
      if (value === '') throw new Error('--expect needs a version, e.g. --expect=v1.2.0');
    } else {
      throw new Error(`unknown argument: ${arg}`);
    }
  }
  return value === null ? null : value.replace(/^v/, '');
}

function main() {
  let expectedVersion;
  try {
    expectedVersion = parseExpect(process.argv.slice(2));
  } catch (e) {
    console.error(`check-versions: ${e.message}`);
    process.exitCode = 2;
    return;
  }
  const { rows, errors } = collect();

  const ref = (field) => {
    const r = rows.find((x) => x.source === 'android' && x.field === field);
    return r ? r.value : null;
  };
  const versionName = ref('versionName');
  const versionCode = ref('versionCode');

  // Which reference each row is compared with
  const expectedFor = (row) => {
    if (row.source === 'android') return row.value;
    if (row.field === 'CurrentVersionCode' || row.field === 'highest changelog') return versionCode;
    return versionName;
  };

  const mismatches = [];
  const width = Math.max(...rows.map((r) => `${r.file} ${r.field}`.length), 20);
  console.log(`Reference: android versionName ${versionName ?? '?'}, versionCode ${versionCode ?? '?'}\n`);
  for (const row of rows) {
    const expected = expectedFor(row);
    const ok = expected !== null && row.value === expected;
    const label = `${row.file} ${row.field}`.padEnd(width);
    console.log(`${ok ? 'ok      ' : 'MISMATCH'}  ${label}  ${row.value}${ok ? '' : `  (expected ${expected ?? '?'})`}`);
    if (!ok) mismatches.push({ ...row, expected });
  }

  // Release tag (--expect) against the reference versionName
  if (expectedVersion !== null) {
    const ok = versionName !== null && expectedVersion === versionName;
    const label = '--expect (release tag)'.padEnd(width);
    console.log(`${ok ? 'ok      ' : 'MISMATCH'}  ${label}  ${expectedVersion}${ok ? '' : `  (android versionName is ${versionName ?? '?'})`}`);
    if (!ok) mismatches.push({ file: '--expect', field: '(release tag)', value: expectedVersion, expected: versionName });
  }

  if (errors.length) {
    console.log('\nUnreadable sources:');
    for (const e of errors) console.log(`  - ${e}`);
  }

  if (mismatches.length || errors.length || versionName === null || versionCode === null) {
    if (mismatches.length) {
      console.log('\nDiff (expected -> found):');
      for (const m of mismatches) {
        console.log(`  ${m.file} ${m.field}: ${m.expected ?? '?'} -> ${m.value}`);
      }
    }
    console.log(`\nFAILED: ${mismatches.length} mismatch(es), ${errors.length} unreadable source(s).`);
    process.exitCode = 1;
    return;
  }
  console.log(`\nOK: all ${rows.length} version fields match ${versionName} (${versionCode}).`);
}

try {
  main();
} catch (e) {
  console.error(`check-versions: internal error: ${e.stack || e}`);
  process.exitCode = 2;
}
