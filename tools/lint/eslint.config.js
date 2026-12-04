'use strict';

// ESLint for the JavaScript in this repository: correctness rules only, no formatting rules.
// The lint toolchain lives here so that companion/ and extension/ gain no dependency.
//
// Run from the repository root:
//   npm ci --prefix tools/lint
//   npx --prefix tools/lint eslint -c tools/lint/eslint.config.js .
//
// Rules that still fail on the current code are set to "warn" below (see KNOWN_FINDINGS), so the
// command exits 0. Fix the findings in the code area that owns the file, then move the rule back
// to "error" by removing it from KNOWN_FINDINGS.

const path = require('node:path');
const js = require('@eslint/js');
const globals = require('globals');

// Patterns are relative to the repository root, whichever directory ESLint is started from.
const basePath = path.resolve(__dirname, '..', '..');

// Rules from js.configs.recommended that currently report findings, downgraded to "warn" so CI
// stays green while the owning area fixes them. Empty: the two findings of the first run
// (no-unused-vars in companion/src/services.js, no-useless-assignment in
// companion/src/sources/gmail.js) were fixed in the companion, so every rule is an error again.
// Example entry: 'no-unused-vars': 'warn',
const KNOWN_FINDINGS = {};

// Options that match deliberate patterns in the code rather than downgrading the rule.
const TUNED = {
  // The extractors match no-break and narrow no-break spaces inside regular expressions on purpose.
  'no-irregular-whitespace': ['error', { skipRegExps: true }],
  // Best-effort calls (closing a socket, showing a popover) intentionally ignore their errors.
  'no-empty': ['error', { allowEmptyCatch: true }],
};

module.exports = [
  {
    basePath,
    ignores: [
      '**/node_modules/**',
      '**/build/**',
      'coverage/**',
      'android/**',
      'assets/**',
      'fastlane/**',
      'store/**',
      // Generated from companion/src by extension/scripts/sync-shared.js; linted at its source.
      'extension/lib/extract.js',
      'extension/lib/services.json',
    ],
  },

  {
    basePath,
    files: ['**/*.js', '**/*.cjs', '**/*.mjs'],
    ...js.configs.recommended,
    languageOptions: {
      ecmaVersion: 2024,
      sourceType: 'commonjs',
      globals: { ...globals.node },
    },
    linterOptions: {
      reportUnusedDisableDirectives: 'error',
    },
    rules: {
      ...js.configs.recommended.rules,
      ...TUNED,
      ...KNOWN_FINDINGS,
    },
  },

  // ES modules, if any are added later.
  {
    basePath,
    files: ['**/*.mjs'],
    languageOptions: { sourceType: 'module' },
  },

  // Extension runtime code: classic scripts in the service worker, the content script and the
  // options and popup pages. The lib/ files also export through `module` for the Node tests.
  {
    basePath,
    files: ['extension/**/*.js'],
    ignores: ['extension/scripts/**', 'extension/test/**'],
    languageOptions: {
      sourceType: 'script',
      globals: {
        ...globals.browser,
        ...globals.serviceworker,
        ...globals.webextensions,
        module: 'readonly',
      },
    },
  },
];
