'use strict';

// Loads the committed WebAssembly module (wasm/) under Node for the tests: the no-modules glue is evaluated as
// text, the module instantiated synchronously, and lib/core.js wraps it as in the service worker. Not a test file.

const fs = require('node:fs');
const path = require('node:path');
const { create } = require('../lib/core.js');

const EXT = path.join(__dirname, '..');
const GLUE = path.join(EXT, 'wasm', 'codehop_wasm.js');
const WASM = path.join(EXT, 'wasm', 'codehop_wasm_bg.wasm');

let core = null;

/** The core, ready to call */
function loadCore() {
  if (!core) {
    const wb = new Function(`${fs.readFileSync(GLUE, 'utf8')}\nreturn wasm_bindgen;`)();
    wb.initSync({ module: fs.readFileSync(WASM) });
    core = create(wb);
    core.ready = Promise.resolve(core);
  }
  return core;
}

module.exports = { loadCore, GLUE, WASM };
