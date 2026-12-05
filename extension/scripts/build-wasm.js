'use strict';

// Builds the WebAssembly module of the extension from rust/crates/codehop-wasm and writes it to extension/wasm/:
//   codehop_wasm_bg.wasm   the module (codehop-core plus the bindings)
//   codehop_wasm.js        wasm-bindgen's glue for classic scripts (--target no-modules): importScripts() in the
//                          service worker, a <script> in extension pages, evaluated as text in the Node tests
//   BUILD.json             the toolchain versions and the SHA-256 of both files and of the Rust inputs, so
//                          scripts/sync-shared.js --check can tell without a Rust toolchain that the module is stale
// Both outputs are committed, so the extension loads unpacked without a Rust toolchain.
//
// Usage:  node scripts/build-wasm.js           build and write extension/wasm/
//         node scripts/build-wasm.js --check   build into a temporary folder and fail if extension/wasm/ differs
//                                              (CI: the committed module is the one the sources give)
//
// Needs: rustup with Rust RUST_VERSION and its wasm32-unknown-unknown target, and wasm-bindgen-cli of the version
// the crate pins (cargo install --locked wasm-bindgen-cli --version <version>). Nothing else; no wasm-opt.
//
// Reproducible: the same sources give the same bytes in any checkout folder and target directory on the same build
// host. Panic messages carry source file paths; they are rewritten to fixed ones (/rustc/<commit>/..., /cargo/<crate>/...,
// /codehop/...) with --remap-path-prefix, one mapping per source folder, so no local path or separator remains.
// The host does change the bytes: Cargo mixes the host triple into the metadata of proc-macro crates (serde_derive,
// wasm-bindgen's macro), and every crate that uses them inherits it in its symbol hashes, which decide the order in
// which LLVM sees the functions. The committed module is therefore built on x86_64-pc-windows-msvc, and CI and the
// release check it on Windows. The files codehop-core embeds (shared/services.json, data/psl-trie.txt) are checked
// out with LF line endings everywhere (.gitattributes), so core.autocrlf does not change them.

const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const crypto = require('node:crypto');
const { execFileSync } = require('node:child_process');
const { inputsHash } = require('./wasm-inputs.js');

const EXT = path.join(__dirname, '..');
const RUST = path.join(EXT, '..', 'rust');
const CRATE = path.join(RUST, 'crates', 'codehop-wasm');
const OUT = path.join(EXT, 'wasm');
const TARGET = 'wasm32-unknown-unknown';
// The toolchain the committed module was built with; another rustc version gives other bytes
const RUST_VERSION = '1.95.0';
const NAME = 'codehop_wasm';

const check = process.argv.includes('--check');

function run(cmd, args, opts = {}) {
  return execFileSync(cmd, args, { encoding: 'utf8', stdio: ['ignore', 'pipe', 'inherit'], maxBuffer: 64 << 20, ...opts });
}

function fail(msg) {
  console.error(`build-wasm: ${msg}`);
  process.exit(1);
}

/** rustup toolchain to use: "+1.95.0" if installed, else the default one if it is that version */
function toolchain() {
  for (const args of [[`+${RUST_VERSION}`], []]) {
    try {
      const v = run('rustc', [...args, '-vV']);
      const release = /^release: (.+)$/m.exec(v);
      if (release && release[1].trim() === RUST_VERSION) {
        return { args, commit: /^commit-hash: (.+)$/m.exec(v)[1].trim(), sysroot: run('rustc', [...args, '--print', 'sysroot']).trim() };
      }
    } catch {
      // toolchain not installed
    }
  }
  return fail(`Rust ${RUST_VERSION} is needed: rustup toolchain install ${RUST_VERSION} --profile minimal --target ${TARGET}`);
}

function pinnedBindgen() {
  const toml = fs.readFileSync(path.join(CRATE, 'Cargo.toml'), 'utf8');
  const m = /^wasm-bindgen\s*=\s*"=([^"]+)"/m.exec(toml);
  if (!m) fail('rust/crates/codehop-wasm/Cargo.toml must pin wasm-bindgen with "=<version>"');
  return m[1];
}

function bindgenCli(version) {
  let v = '';
  try {
    v = run('wasm-bindgen', ['--version']).trim();
  } catch {
    // not installed
  }
  if (v !== `wasm-bindgen ${version}`) {
    fail(`wasm-bindgen-cli ${version} is needed (found: ${v || 'none'}): cargo install --locked wasm-bindgen-cli --version ${version}`);
  }
}

/** Folders below `dir` (itself included) that hold .rs files, shallow ones first */
function sourceDirs(dir) {
  const out = [];
  const walk = (d) => {
    let entries;
    try {
      entries = fs.readdirSync(d, { withFileTypes: true });
    } catch {
      return;
    }
    if (entries.some((e) => e.isFile() && e.name.endsWith('.rs'))) out.push(d);
    for (const e of entries) if (e.isDirectory() && e.name !== 'target' && !e.name.startsWith('.')) walk(path.join(d, e.name));
  };
  walk(dir);
  return out;
}

/** Packages the module is built from: codehop-wasm and its normal dependencies (proc macros run on the host) */
function packages(tc) {
  const meta = JSON.parse(run('cargo', [...tc.args, 'metadata', '--format-version', '1', '--locked', '--filter-platform', TARGET], { cwd: RUST }));
  const byId = new Map(meta.packages.map((p) => [p.id, p]));
  const nodes = new Map(meta.resolve.nodes.map((n) => [n.id, n]));
  const root = meta.packages.find((p) => p.name === 'codehop-wasm');
  const seen = new Set();
  const stack = [root.id];
  while (stack.length) {
    const id = stack.pop();
    if (seen.has(id)) continue;
    seen.add(id);
    for (const d of nodes.get(id).deps) if (d.dep_kinds.some((k) => k.kind === null)) stack.push(d.pkg);
  }
  return { list: [...seen].map((id) => byId.get(id)), workspaceRoot: meta.workspace_root, workspace: new Set(meta.workspace_members) };
}

/**
 * --remap-path-prefix for every source folder. rustc applies the last mapping that matches, so shallow folders come
 * first. Each target ends in "/" and only a file name follows it, so no native separator is joined in.
 */
function remaps(tc, pkgs) {
  const flags = [];
  const add = (from, to) => flags.push(`--remap-path-prefix=${from}=${to}`);
  // The standard library: rustc names its files after the local rust-src component when it is installed
  add(path.join(tc.sysroot, 'lib', 'rustlib', 'src', 'rust'), `/rustc/${tc.commit}/`);
  for (const p of pkgs.list) {
    const root = path.dirname(p.manifest_path);
    const member = pkgs.workspace.has(p.id);
    const base = member ? `/codehop/${path.relative(pkgs.workspaceRoot, root).split(path.sep).join('/')}` : `/cargo/${p.name}-${p.version}`;
    for (const dir of sourceDirs(root)) {
      const rel = path.relative(root, dir).split(path.sep).filter(Boolean);
      const to = [base, ...rel].join('/') + '/';
      add(dir, to);
      // Cargo passes the files of workspace members relative to the workspace root
      if (member) add(path.relative(pkgs.workspaceRoot, dir), to);
    }
  }
  return flags;
}

function sha256(buf) {
  return crypto.createHash('sha256').update(buf).digest('hex');
}

function build(outDir) {
  const tc = toolchain();
  const bindgen = pinnedBindgen();
  bindgenCli(bindgen);
  const pkgs = packages(tc);
  const targetDir = process.env.CARGO_TARGET_DIR || path.join(RUST, 'target');
  const env = {
    ...process.env,
    // \x1f-separated, so folders with spaces stay one argument
    CARGO_ENCODED_RUSTFLAGS: remaps(tc, pkgs).join('\x1f'),
    // Same bytes whatever the machine: no incremental state, one codegen unit (profile.release)
    CARGO_INCREMENTAL: '0',
  };
  delete env.RUSTFLAGS;
  execFileSync('cargo', [...tc.args, 'build', '-p', 'codehop-wasm', '--release', '--locked', '--target', TARGET], { cwd: RUST, env, stdio: 'inherit' });
  const wasm = path.join(targetDir, TARGET, 'release', `${NAME}.wasm`);
  fs.mkdirSync(outDir, { recursive: true });
  run('wasm-bindgen', ['--target', 'no-modules', '--no-typescript', '--out-dir', outDir, '--out-name', NAME, wasm]);
  const glue = path.join(outDir, `${NAME}.js`);
  const header = '// GENERATED by extension/scripts/build-wasm.js from rust/crates/codehop-wasm - do not edit\n/* eslint-disable */\n';
  fs.writeFileSync(glue, header + fs.readFileSync(glue, 'utf8').replace(/\r\n/g, '\n'));
  const wasmOut = fs.readFileSync(path.join(outDir, `${NAME}_bg.wasm`));
  const info = {
    rust: RUST_VERSION,
    wasmBindgen: bindgen,
    inputs: inputsHash(),
    files: {
      [`${NAME}_bg.wasm`]: { bytes: wasmOut.length, sha256: sha256(wasmOut) },
      [`${NAME}.js`]: { bytes: fs.statSync(glue).size, sha256: sha256(fs.readFileSync(glue)) },
    },
  };
  fs.writeFileSync(path.join(outDir, 'BUILD.json'), JSON.stringify(info, null, 2) + '\n');
  return info;
}

if (check) {
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'codehop-wasm-'));
  try {
    const fresh = build(tmp);
    let stale = 0;
    for (const f of [`${NAME}_bg.wasm`, `${NAME}.js`, 'BUILD.json']) {
      const a = fs.existsSync(path.join(OUT, f)) ? fs.readFileSync(path.join(OUT, f)) : null;
      const b = fs.readFileSync(path.join(tmp, f));
      if (!a || !a.equals(b)) {
        console.error(`differs from a fresh build: extension/wasm/${f} - run "node scripts/build-wasm.js"`);
        stale++;
      }
    }
    if (stale) {
      // CI uploads this folder, so the fresh build can be compared or committed
      if (process.env.WASM_CHECK_OUT) fs.cpSync(tmp, process.env.WASM_CHECK_OUT, { recursive: true });
      process.exitCode = 1;
    } else console.log(`extension/wasm/ matches a fresh build (${fresh.files[`${NAME}_bg.wasm`].bytes} bytes)`);
  } finally {
    fs.rmSync(tmp, { recursive: true, force: true });
  }
} else {
  const info = build(OUT);
  console.log(`extension/wasm/: ${info.files[`${NAME}_bg.wasm`].bytes} bytes wasm, ${info.files[`${NAME}.js`].bytes} bytes glue`);
}
