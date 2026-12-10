// Draws the app icon (white flame on an orange tile) as build/icon.png, 256x256. No dependencies.
const fs = require('fs'), path = require('path'), zlib = require('zlib');
const N = 256, SS = 4;

const CRC = Array.from({ length: 256 }, (_, n) => { let c = n; for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1; return c >>> 0; });
const crc32 = b => { let c = 0xffffffff; for (const x of b) c = CRC[(c ^ x) & 255] ^ (c >>> 8); return (c ^ 0xffffffff) >>> 0; };
function chunk(type, data) {
  const len = Buffer.alloc(4); len.writeUInt32BE(data.length);
  const td = Buffer.concat([Buffer.from(type), data]);
  const crc = Buffer.alloc(4); crc.writeUInt32BE(crc32(td));
  return Buffer.concat([len, td, crc]);
}

const inRoundRect = (x, y, r) => {
  const m = 8, a = m + r, b = N - m - r;
  const cx = Math.min(Math.max(x, a), b), cy = Math.min(Math.max(y, a), b);
  return (x - cx) ** 2 + (y - cy) ** 2 <= r * r && x >= m && x <= N - m && y >= m && y <= N - m;
};
// Teardrop flame: round base, tapering to a slightly leaning tip.
function inFlame(x, y, baseY, r, tipY, lean) {
  if ((x - 128) ** 2 + (y - baseY) ** 2 <= r * r) return true;
  if (y < tipY || y > baseY) return false;
  const t = (y - tipY) / (baseY - tipY);           // 0 at tip, 1 at base
  const half = r * Math.pow(t, 0.75);
  const cx = 128 + lean * (1 - t) * (1 - t);
  return Math.abs(x - cx) <= half;
}

const raw = Buffer.alloc(N * (N * 4 + 1));
for (let y = 0; y < N; y++) {
  raw[y * (N * 4 + 1)] = 0;
  for (let x = 0; x < N; x++) {
    let R = 0, G = 0, B = 0, A = 0;
    for (let sy = 0; sy < SS; sy++) for (let sx = 0; sx < SS; sx++) {
      const px = x + (sx + .5) / SS, py = y + (sy + .5) / SS;
      if (!inRoundRect(px, py, 56)) continue;
      const g = py / N;
      let c = [255, Math.round(176 - 90 * g), Math.round(32 - 10 * g)]; // amber -> orange-red
      if (inFlame(px, py, 160, 62, 34, 18)) c = [255, 255, 255];
      if (inFlame(px, py, 178, 28, 108, -8)) c = [255, 138, 0];
      R += c[0]; G += c[1]; B += c[2]; A += 255;
    }
    const n = SS * SS, i = y * (N * 4 + 1) + 1 + x * 4, cov = A / 255;
    raw[i] = cov ? R / cov : 0; raw[i + 1] = cov ? G / cov : 0; raw[i + 2] = cov ? B / cov : 0; raw[i + 3] = A / n;
  }
}
const ihdr = Buffer.alloc(13); ihdr.writeUInt32BE(N, 0); ihdr.writeUInt32BE(N, 4); ihdr[8] = 8; ihdr[9] = 6;
const png = Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), chunk('IHDR', ihdr), chunk('IDAT', zlib.deflateSync(raw, { level: 9 })), chunk('IEND', Buffer.alloc(0))]);
const out = path.join(__dirname, '..', 'build', 'icon.png');
fs.mkdirSync(path.dirname(out), { recursive: true });
fs.writeFileSync(out, png);
console.log('Wrote', out);
