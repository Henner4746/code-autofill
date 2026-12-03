// Re-render all PNG assets from the HTML sources in this folder.
// Usage: node assets/src/render.js   (needs Google Chrome or Microsoft Edge installed)
'use strict';
const { execFileSync } = require('node:child_process');
const fs = require('node:fs');
const path = require('node:path');
const { pathToFileURL } = require('node:url');

const CANDIDATES = [
  process.env.CHROME_PATH,
  'C:/Program Files/Google/Chrome/Application/chrome.exe',
  'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe',
  '/usr/bin/google-chrome',
  '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
].filter(Boolean);
const chrome = CANDIDATES.find((p) => fs.existsSync(p));
if (!chrome) throw new Error('Chrome/Edge not found - set CHROME_PATH');

const JOBS = [
  // [html source, output png, width, height, transparent]
  ['logo.html', 'logo-128.png', 128, 128, true],
  ['social-preview.html', 'social-preview.png', 1280, 640, false],
  ['demo.html', 'demo.png', 1400, 800, false],
  ['keyboard-strip.html', 'keyboard-strip.png', 1200, 800, false],
];

const only = process.argv.slice(2);
for (const [src, out, w, h, transparent] of JOBS) {
  if (only.length && !only.includes(src) && !only.includes(out)) continue;
  const outPath = path.resolve(__dirname, '..', out);
  const args = [
    '--headless=new', '--disable-gpu', '--hide-scrollbars', '--no-first-run',
    '--force-device-scale-factor=1', `--window-size=${w},${h}`,
    `--screenshot=${outPath}`,
  ];
  if (transparent) args.push('--default-background-color=00000000');
  args.push(pathToFileURL(path.join(__dirname, src)).href);
  execFileSync(chrome, args, { stdio: 'ignore' });
  console.log('rendered', out);
}
