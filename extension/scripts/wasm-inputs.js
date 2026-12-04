'use strict';

// The inputs of extension/wasm/ and one hash over them. build-wasm.js writes it into wasm/BUILD.json;
// sync-shared.js --check compares it with the sources, so a change to codehop-core, codehop-wasm, the crates they
// use (their Cargo.lock entries), the release profile or the service list that was not followed by a rebuild is
// caught without a Rust toolchain. Changes elsewhere in the workspace (the companion's or the app's crates and
// dependencies) leave the hash alone.

const fs = require('node:fs');
const path = require('node:path');
const crypto = require('node:crypto');

const RUST = path.join(__dirname, '..', '..', 'rust');

// Folders and files hashed whole (relative to rust/). codehop-core embeds companion/src/services.json.
const SOURCES = ['crates/codehop-core', 'crates/codehop-wasm', '../companion/src/services.json'];

const read = (f) => fs.readFileSync(f, 'utf8').replace(/\r\n/g, '\n');

/** Cargo.lock entries of codehop-wasm and everything it depends on (all targets), in a stable order */
function lockClosure() {
  const blocks = read(path.join(RUST, 'Cargo.lock'))
    .split(/\n(?=\[\[package\]\]\n)/)
    .filter((b) => b.startsWith('[[package]]'))
    .map((text) => {
      const field = (k) => (new RegExp(`^${k} = "([^"]*)"`, 'm').exec(text) || [])[1];
      const deps = /^dependencies = \[\n([\s\S]*?)\n\]/m.exec(text);
      return {
        text: text.trim(),
        name: field('name'),
        version: field('version'),
        deps: deps ? deps[1].split('\n').map((l) => l.trim().replace(/^"|",?$/g, '')) : [],
      };
    });
  const find = (dep) => {
    const [name, version] = dep.split(' ');
    return blocks.find((b) => b.name === name && (!version || b.version === version));
  };
  const seen = new Set();
  const stack = [find('codehop-wasm')];
  while (stack.length) {
    const b = stack.pop();
    if (!b || seen.has(b)) continue;
    seen.add(b);
    for (const d of b.deps) stack.push(find(d));
  }
  return [...seen].map((b) => b.text).sort();
}

/** The workspace manifest's sections that change the module: package metadata (version) and the release profile */
function workspaceSettings() {
  const toml = read(path.join(RUST, 'Cargo.toml'));
  return ['workspace.package', 'profile.release'].map((name) => {
    const m = new RegExp(`^\\[${name.replace('.', '\\.')}\\]\\n([\\s\\S]*?)(?=\\n\\[|$)`, 'm').exec(toml);
    return `[${name}]\n${m ? m[1].trim() : ''}`;
  });
}

/** SHA-256 over the inputs (file names and contents with line endings normalised, so every checkout agrees) */
function inputsHash() {
  const h = crypto.createHash('sha256');
  const files = [];
  const walk = (f) => {
    if (fs.statSync(f).isDirectory()) {
      for (const e of fs.readdirSync(f).sort()) if (e !== 'target') walk(path.join(f, e));
    } else files.push(f);
  };
  for (const rel of SOURCES) walk(path.join(RUST, rel));
  for (const f of files) h.update(`${path.relative(RUST, f).split(path.sep).join('/')}\0${read(f)}\0`);
  for (const part of [...workspaceSettings(), ...lockClosure()]) h.update(`${part}\0`);
  return h.digest('hex');
}

module.exports = { SOURCES, inputsHash, lockClosure };
