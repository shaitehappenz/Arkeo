// Generates a 1024x1024 PNG source icon for Arkeo (deep teal square with a
// white document glyph). No external deps: writes a PNG by hand with zlib.
import { deflateSync } from "node:zlib";
import { writeFileSync, mkdirSync } from "node:fs";

const SIZE = 1024;

function rgba(r, g, b, a = 255) {
  return [r, g, b, a];
}

// Deep teal background matching the app accent.
const BG = rgba(13, 94, 102); // ~ hsl(188 78% 23%)
const WHITE = rgba(255, 255, 255);

const px = Buffer.alloc(SIZE * SIZE * 4);
function set(x, y, [r, g, b, a]) {
  if (x < 0 || y < 0 || x >= SIZE || y >= SIZE) return;
  const i = (y * SIZE + x) * 4;
  px[i] = r;
  px[i + 1] = g;
  px[i + 2] = b;
  px[i + 3] = a;
}

// Fill background with rounded-ish full square (bundlers mask corners anyway).
for (let y = 0; y < SIZE; y++) {
  for (let x = 0; x < SIZE; x++) set(x, y, BG);
}

// Draw a simple white "document" rectangle with a folded corner and lines.
const docX = 320,
  docY = 260,
  docW = 384,
  docH = 504,
  fold = 110;
function inDoc(x, y) {
  if (x < docX || x > docX + docW || y < docY || y > docY + docH) return false;
  // cut the top-right fold triangle
  if (x > docX + docW - fold && y < docY + fold) {
    const dx = x - (docX + docW - fold);
    const dy = y - docY;
    if (dx + dy > fold) return false;
  }
  return true;
}
for (let y = docY; y <= docY + docH; y++) {
  for (let x = docX; x <= docX + docW; x++) {
    if (inDoc(x, y)) set(x, y, WHITE);
  }
}
// Text lines (teal) across the document.
for (let line = 0; line < 5; line++) {
  const ly = docY + 180 + line * 70;
  for (let x = docX + 60; x < docX + docW - 60; x++) {
    for (let t = 0; t < 22; t++) set(x, ly + t, BG);
  }
}

// PNG encode (filter type 0 per scanline).
function chunk(type, data) {
  const len = Buffer.alloc(4);
  len.writeUInt32BE(data.length, 0);
  const typeBuf = Buffer.from(type, "ascii");
  const body = Buffer.concat([typeBuf, data]);
  const crc = Buffer.alloc(4);
  crc.writeUInt32BE(crc32(body) >>> 0, 0);
  return Buffer.concat([len, body, crc]);
}
function crc32(buf) {
  let c = ~0;
  for (let i = 0; i < buf.length; i++) {
    c ^= buf[i];
    for (let k = 0; k < 8; k++) c = (c >>> 1) ^ (0xedb88320 & -(c & 1));
  }
  return ~c;
}

const sig = Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]);
const ihdr = Buffer.alloc(13);
ihdr.writeUInt32BE(SIZE, 0);
ihdr.writeUInt32BE(SIZE, 4);
ihdr[8] = 8; // bit depth
ihdr[9] = 6; // color type RGBA
ihdr[10] = 0;
ihdr[11] = 0;
ihdr[12] = 0;

const raw = Buffer.alloc(SIZE * (SIZE * 4 + 1));
for (let y = 0; y < SIZE; y++) {
  raw[y * (SIZE * 4 + 1)] = 0;
  px.copy(raw, y * (SIZE * 4 + 1) + 1, y * SIZE * 4, (y + 1) * SIZE * 4);
}
const idat = deflateSync(raw);

const png = Buffer.concat([
  sig,
  chunk("IHDR", ihdr),
  chunk("IDAT", idat),
  chunk("IEND", Buffer.alloc(0)),
]);

mkdirSync("src-tauri/icons", { recursive: true });
writeFileSync("app-icon.png", png);
console.log("wrote app-icon.png", png.length, "bytes");
