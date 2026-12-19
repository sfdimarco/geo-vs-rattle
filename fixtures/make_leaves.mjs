// Builds fixtures/leaves.geo: the boots cast, plus parts that exercise every
// code path the character and boots fixtures leave untouched.
//
//   git clone https://github.com/sfdimarco/geo-runtime
//   node make_leaves.mjs <geo-runtime folder>
//
// It derives a cast from v36-test-character-boots.geocast and compiles it with
// geo-runtime's own compiler (tools/geocast-to-geo.mjs). Nothing in the binary
// is written by hand. It writes leaves.geocast (the source) and leaves.geo.
//
// Added coverage:
//   solids     pinch (sin), pear (sin), sack (powf + sin), tube
//   leaves     hosted on the ball body, hosted on the sack, and one with no host
//   hand       a limb whose hand is a SACK (powf inside hand_prof)
//   poses      `w` lerped on a leaf and on the tail; `off` flipping a leaf mid-plan
import fs from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';

const runtime = process.argv[2];
if (!runtime) { console.error('usage: node make_leaves.mjs <geo-runtime folder>'); process.exit(1); }
const here = path.dirname(new URL(import.meta.url).pathname.replace(/^\/([A-Za-z]:)/, '$1'));
const { compile } = await import(pathToFileURL(path.join(runtime, 'tools/geocast-to-geo.mjs')).href);

const doc = JSON.parse(fs.readFileSync(
  path.join(runtime, 'bench/reference/v36-test-character-boots.geocast'), 'utf8'));
doc.name = 'bench fixture: boots + every profile, leaves and a sack hand';
doc.note = 'Derived by fixtures/make_leaves.mjs for the .geo vs Rattle parity gate. A FIXTURE, not a design.';

doc.parts.push(
  { id: 'belly', kind: 'solid', y: [0.3, 0.55], w: 0.12, shape: 'sack', a: 'A', b: 'B' },
  { id: 'neck', kind: 'solid', y: [0.05, 0.2], x: 0.0, w: 0.05, shape: 'pinch', k: 0.4, a: 'B' },
  { id: 'nose', kind: 'solid', y: [0.25, 0.35], x: 0.02, w: 0.04, shape: 'pear', a: 'C' },
  { id: 'antenna', kind: 'solid', y: [0.0, 0.08], x: -0.01, w: 0.01, shape: 'tube', a: 'Y' },
  { id: 'leafA', kind: 'leaf', host: 'body', y: 0.3, w: 0.08, h: 0.22, bow: 0.35, az: 0.6, a: 'A', b: 'C' },
  { id: 'leafB', kind: 'leaf', host: 'belly', y: 0.4, w: 0.05, h: 0.15, bow: -0.2, az: -1.2, a: 'B' },
  { id: 'leafFree', kind: 'leaf', y: 0.5, w: 0.06, h: 0.1, bow: 0.1, a: 'Y' },
  { id: 'tail', kind: 'limb', host: 'body',
    from: { r: 0.2, az: 3.0, y: 0.5 }, mid: { r: 0.3, az: 3.05, y: 0.55 }, to: { r: 0.36, az: 3.1, y: 0.62 },
    w: 0.018, taper: 0.3, hand: 'sack', handK: 0.5, handScale: 1.2, handLen: 2.4, handBack: 0.5,
    a: 'C', b: 'C', handA: 'Y' },
);

doc.poses.rest.leafA = { w: 0.08 };
doc.poses.reach.leafA = { w: 0.12 };
doc.poses.stomp.leafB = { off: true };
doc.poses.rest.tail = { w: 0.018 };
doc.poses.stomp.tail = { w: 0.03, to: { r: 0.4, az: 2.6, y: 0.7 } };

const { bin, info } = compile(doc);
fs.writeFileSync(path.join(here, 'leaves.geocast'), JSON.stringify(doc, null, 1));
fs.writeFileSync(path.join(here, 'leaves.geo'), bin);
console.log(`leaves.geo ${info.bytes} bytes, ceiling ${info.maxVerts} verts`);
