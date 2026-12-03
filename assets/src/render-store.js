// Render the store listing graphics (F-Droid / Google Play, fastlane layout) from the HTML sources here.
// Usage: node assets/src/render-store.js [job-name ...]   (needs Google Chrome or Microsoft Edge)
// Output: fastlane/metadata/android/<locale>/images/...
//   icon.png 512x512 (with alpha), featureGraphic.png 1024x500 and phoneScreenshots/N.png 1080x1920
//   (both saved as 24-bit PNG without alpha, as Google Play requires).
'use strict';
const { execFileSync } = require('node:child_process');
const fs = require('node:fs');
const path = require('node:path');
const zlib = require('node:zlib');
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

const META = path.resolve(__dirname, '..', '..', 'fastlane', 'metadata', 'android');
const LOCALES = { 'en-US': 'en', 'de-DE': 'de' };

// [name, html source, output path inside images/, width, height, keepAlpha]
const JOBS = [
  ['icon', 'icon-512.html', 'icon.png', 512, 512, true],
  ['feature', 'feature-graphic.html', 'featureGraphic.png', 1024, 500, false],
  ['phone1', 'phone-keyboard.html', 'phoneScreenshots/1.png', 1080, 1920, false],
  ['phone2', 'phone-app.html', 'phoneScreenshots/2.png', 1080, 1920, false],
  ['phone3', 'phone-notification.html', 'phoneScreenshots/3.png', 1080, 1920, false],
  ['phone4', 'phone-how.html', 'phoneScreenshots/4.png', 1080, 1920, false],
];

// ---- minimal PNG re-encoder: RGBA -> RGB (composited over white) -------------
function stripAlpha(file) {
  const buf = fs.readFileSync(file);
  let pos = 8;
  let ihdr;
  const idat = [];
  while (pos < buf.length) {
    const len = buf.readUInt32BE(pos);
    const type = buf.toString('latin1', pos + 4, pos + 8);
    const data = buf.subarray(pos + 8, pos + 8 + len);
    if (type === 'IHDR') ihdr = data;
    else if (type === 'IDAT') idat.push(data);
    pos += 12 + len;
  }
  const w = ihdr.readUInt32BE(0);
  const h = ihdr.readUInt32BE(4);
  const depth = ihdr[8];
  const colorType = ihdr[9];
  if (depth !== 8 || ihdr[12] !== 0) throw new Error(`${file}: unsupported PNG (depth ${depth})`);
  if (colorType === 2) return; // already RGB
  if (colorType !== 6) throw new Error(`${file}: unsupported color type ${colorType}`);

  const bpp = 4;
  const stride = w * bpp;
  const raw = zlib.inflateSync(Buffer.concat(idat));
  const px = Buffer.alloc(h * stride);
  for (let y = 0; y < h; y++) {
    const ft = raw[y * (stride + 1)];
    const src = raw.subarray(y * (stride + 1) + 1, (y + 1) * (stride + 1));
    const out = px.subarray(y * stride, (y + 1) * stride);
    const prev = y ? px.subarray((y - 1) * stride, y * stride) : null;
    for (let i = 0; i < stride; i++) {
      const a = i >= bpp ? out[i - bpp] : 0;
      const b = prev ? prev[i] : 0;
      const c = prev && i >= bpp ? prev[i - bpp] : 0;
      let v = src[i];
      if (ft === 1) v += a;
      else if (ft === 2) v += b;
      else if (ft === 3) v += (a + b) >> 1;
      else if (ft === 4) {
        const p = a + b - c;
        const pa = Math.abs(p - a), pb = Math.abs(p - b), pc = Math.abs(p - c);
        v += pa <= pb && pa <= pc ? a : pb <= pc ? b : c;
      }
      out[i] = v & 0xff;
    }
  }

  const rgbStride = w * 3;
  const rows = Buffer.alloc(h * (rgbStride + 1));
  for (let y = 0; y < h; y++) {
    const o = y * (rgbStride + 1);
    rows[o] = 1; // filter "Sub"
    let pr = 0, pg = 0, pb = 0;
    for (let x = 0; x < w; x++) {
      const s = y * stride + x * 4;
      const al = px[s + 3] / 255;
      const r = Math.round(px[s] * al + 255 * (1 - al));
      const g = Math.round(px[s + 1] * al + 255 * (1 - al));
      const bl = Math.round(px[s + 2] * al + 255 * (1 - al));
      rows[o + 1 + x * 3] = (r - pr) & 0xff;
      rows[o + 2 + x * 3] = (g - pg) & 0xff;
      rows[o + 3 + x * 3] = (bl - pb) & 0xff;
      pr = r; pg = g; pb = bl;
    }
  }
  const chunk = (type, data) => {
    const len = Buffer.alloc(4);
    len.writeUInt32BE(data.length);
    const td = Buffer.concat([Buffer.from(type, 'latin1'), data]);
    const crc = Buffer.alloc(4);
    crc.writeUInt32BE(zlib.crc32(td) >>> 0);
    return Buffer.concat([len, td, crc]);
  };
  const hdr = Buffer.alloc(13);
  hdr.writeUInt32BE(w, 0);
  hdr.writeUInt32BE(h, 4);
  hdr[8] = 8; hdr[9] = 2; hdr[10] = 0; hdr[11] = 0; hdr[12] = 0;
  fs.writeFileSync(file, Buffer.concat([
    buf.subarray(0, 8),
    chunk('IHDR', hdr),
    chunk('IDAT', zlib.deflateSync(rows, { level: 9 })),
    chunk('IEND', Buffer.alloc(0)),
  ]));
}

// ---- render ------------------------------------------------------------------
const only = process.argv.slice(2);
for (const [name, src, out, w, h, keepAlpha] of JOBS) {
  if (only.length && !only.includes(name) && !only.includes(src)) continue;
  for (const [locale, lang] of Object.entries(LOCALES)) {
    const outPath = path.join(META, locale, 'images', out);
    fs.mkdirSync(path.dirname(outPath), { recursive: true });
    const args = [
      '--headless=new', '--disable-gpu', '--hide-scrollbars', '--no-first-run',
      '--force-device-scale-factor=1', `--window-size=${w},${h}`,
      '--virtual-time-budget=3000', `--screenshot=${outPath}`,
    ];
    if (keepAlpha) args.push('--default-background-color=00000000');
    args.push(`${pathToFileURL(path.join(__dirname, src)).href}?lang=${lang}`);
    execFileSync(chrome, args, { stdio: 'ignore' });
    if (!keepAlpha) stripAlpha(outPath);
    console.log('rendered', path.relative(process.cwd(), outPath));
  }
}
