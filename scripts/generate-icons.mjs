import fs from "node:fs";
import path from "node:path";
import zlib from "node:zlib";

const ROOT = path.resolve(process.cwd(), "src-tauri/icons");
fs.mkdirSync(ROOT, { recursive: true });

const CRC_TABLE = (() => {
  const table = new Int32Array(256);
  for (let n = 0; n < 256; n += 1) {
    let c = n;
    for (let k = 0; k < 8; k += 1) {
      c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    }
    table[n] = c;
  }
  return table;
})();

function crc32(buffer) {
  let c = 0xffffffff;
  for (let i = 0; i < buffer.length; i += 1) {
    c = CRC_TABLE[(c ^ buffer[i]) & 0xff] ^ (c >>> 8);
  }
  return (c ^ 0xffffffff) >>> 0;
}

function chunk(type, data) {
  const length = Buffer.alloc(4);
  length.writeUInt32BE(data.length, 0);
  const typeBuffer = Buffer.from(type, "ascii");
  const crc = Buffer.alloc(4);
  crc.writeUInt32BE(crc32(Buffer.concat([typeBuffer, data])), 0);
  return Buffer.concat([length, typeBuffer, data, crc]);
}

function encodePng(width, height, rgba) {
  const signature = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(width, 0);
  ihdr.writeUInt32BE(height, 4);
  ihdr[8] = 8;
  ihdr[9] = 6;
  const raw = Buffer.alloc((width * 4 + 1) * height);
  for (let y = 0; y < height; y += 1) {
    const rowStart = y * (width * 4 + 1);
    raw[rowStart] = 0;
    rgba.copy(raw, rowStart + 1, y * width * 4, (y + 1) * width * 4);
  }
  return Buffer.concat([
    signature,
    chunk("IHDR", ihdr),
    chunk("IDAT", zlib.deflateSync(raw, { level: 9 })),
    chunk("IEND", Buffer.alloc(0)),
  ]);
}

function inRoundRect(x, y, x0, y0, x1, y1, radius) {
  if (x < x0 || y < y0 || x > x1 || y > y1) return false;
  const cx = Math.min(Math.max(x, x0 + radius), x1 - radius);
  const cy = Math.min(Math.max(y, y0 + radius), y1 - radius);
  const dx = x - cx;
  const dy = y - cy;
  return dx * dx + dy * dy <= radius * radius;
}

function render(size) {
  const image = Buffer.alloc(size * size * 4);

  const put = (x, y, r, g, b) => {
    if (x < 0 || y < 0 || x >= size || y >= size) return;
    const index = (y * size + x) * 4;
    image[index] = r;
    image[index + 1] = g;
    image[index + 2] = b;
    image[index + 3] = 255;
  };

  for (let y = 0; y < size; y += 1) {
    for (let x = 0; x < size; x += 1) {
      const t = y / size;
      const r = Math.round(20 + 44 * t);
      const g = Math.round(120 - 40 * t);
      const b = Math.round(140 + 80 * t);
      put(x, y, r, g, b);
    }
  }

  const fillRoundRect = (x0, y0, x1, y1, radius, color) => {
    for (let y = Math.ceil(y0); y <= Math.floor(y1); y += 1) {
      for (let x = Math.ceil(x0); x <= Math.floor(x1); x += 1) {
        if (inRoundRect(x, y, x0, y0, x1, y1, radius)) {
          put(x, y, color[0], color[1], color[2]);
        }
      }
    }
  };

  const bx0 = size * 0.2;
  const by0 = size * 0.34;
  const bx1 = size * 0.74;
  const by1 = size * 0.64;
  const thick = Math.max(2, size * 0.045);
  const radius = size * 0.07;

  fillRoundRect(bx0, by0, bx1, by1, radius, [235, 245, 255]);
  fillRoundRect(
    bx0 + thick,
    by0 + thick,
    bx1 - thick,
    by1 - thick,
    Math.max(1, radius - thick),
    [53, 208, 186],
  );
  fillRoundRect(
    bx0 + thick * 2,
    by0 + thick * 2,
    bx1 - thick * 2,
    by1 - thick * 2,
    Math.max(1, radius - thick * 2),
    [20, 150, 138],
  );

  const nubRadius = Math.max(1, size * 0.02);
  fillRoundRect(
    bx1 - 1,
    size * 0.45,
    bx1 + thick * 1.8,
    size * 0.55,
    nubRadius,
    [235, 245, 255],
  );

  return image;
}

function writePng(filename, size) {
  const image = render(size);
  fs.writeFileSync(path.join(ROOT, filename), encodePng(size, size, image));
}

function makeIco(png128, png32) {
  const count = 2;
  const header = Buffer.alloc(6);
  header.writeUInt16LE(0, 0);
  header.writeUInt16LE(1, 2);
  header.writeUInt16LE(count, 4);

  const entries = [];
  const payloads = [];
  const add = (width, height, png) => {
    const entry = Buffer.alloc(16);
    entry.writeUInt8(width === 256 ? 0 : width, 0);
    entry.writeUInt8(height === 256 ? 0 : height, 1);
    entry.writeUInt8(0, 2);
    entry.writeUInt8(0, 3);
    entry.writeUInt16LE(1, 4);
    entry.writeUInt16LE(32, 6);
    entry.writeUInt32LE(png.length, 8);
    entry.writeUInt32LE(6 + 16 * count + payloads.reduce((sum, p) => sum + p.length, 0), 12);
    entries.push(entry);
    payloads.push(png);
  };

  add(32, 32, png32);
  add(128, 128, png128);

  return Buffer.concat([header, ...entries, ...payloads]);
}

function makeIcns(png128, png256, png512) {
  const pieces = [];
  const add = (type, png) => {
    const length = Buffer.alloc(4);
    length.writeUInt32BE(8 + png.length, 0);
    pieces.push(length, Buffer.from(type, "ascii"), png);
  };
  add("icp4", png128);
  add("icp5", png256);
  add("ic07", png512);
  return Buffer.concat(pieces);
}

writePng("32x32.png", 32);
writePng("128x128.png", 128);
writePng("128x128@2x.png", 256);
writePng("512x512.png", 512);

const png32 = fs.readFileSync(path.join(ROOT, "32x32.png"));
const png128 = fs.readFileSync(path.join(ROOT, "128x128.png"));
const png256 = fs.readFileSync(path.join(ROOT, "128x128@2x.png"));
const png512 = fs.readFileSync(path.join(ROOT, "512x512.png"));

fs.writeFileSync(path.join(ROOT, "icon.ico"), makeIco(png128, png32));
fs.writeFileSync(path.join(ROOT, "icon.icns"), makeIcns(png128, png256, png512));

console.log("Icons generated in", ROOT);