#!/usr/bin/env node
// Renders the Homebrew cask from packaging/homebrew/openconnect-ui.rb.in (task 034 AC 3, AC 8,
// plan G3). Zero dependencies; Node >= 20.
//
// usage: node scripts/release/render-cask.mjs --version X.Y.Z --sha-arm64 <hex> --sha-x86_64 <hex>
//          --min-arm64 <M.0> --min-x86_64 <M.0> --bundle-id <id> --template <file> --out <file>
// Each flag exactly once. Values (closed lists; anything else → exit 2 naming the flag):
//   --version        scripts/lib/semver.mjs X.Y.Z
//   --sha-*          64 lower-case hex digits
//   --min-*          the app's LSMinimumSystemVersion, one of MACOS_NAMES' keys
//   --bundle-id      lower-case reverse-DNS: [a-z0-9]+ then one or more .[a-z0-9-]+
// Template placeholders (closed list, PLACEHOLDERS): every `@[A-Z0-9_]+@` in the template must be
// one of them and each must appear (else exit 2). @ARCH_DEPENDS_ON@ and @DEPENDS_ON@ each fill a
// line of their own: equal minimums → one top-level `depends_on macos: :<name>` at @DEPENDS_ON@;
// different → `on_arm` / `on_intel` blocks at @ARCH_DEPENDS_ON@ (the order brew style wants). A
// placeholder line that renders empty is dropped with the blank line after it.
// Prints `render-cask: <out>`. Exit: 0 written; 2 a refused value, flag or template.
import { readFileSync, writeFileSync } from 'node:fs';
import { parseVersion } from '../lib/semver.mjs';

/** The macOS releases a cask minimum may name (Homebrew's MacOSVersion symbols). */
export const MACOS_NAMES = Object.freeze({
  '13.0': 'ventura',
  '14.0': 'sonoma',
  '15.0': 'sequoia',
  '26.0': 'tahoe',
});
const PLACEHOLDERS = ['VERSION', 'SHA256_ARM64', 'SHA256_X86_64', 'BUNDLE_ID', 'ARCH_DEPENDS_ON', 'DEPENDS_ON'];
const FLAGS = ['--version', '--sha-arm64', '--sha-x86_64', '--min-arm64', '--min-x86_64', '--bundle-id', '--template', '--out'];

function die(message) {
  process.stderr.write(`render-cask: ${message}\n`);
  process.exit(2);
}

const argv = process.argv.slice(2);
const opt = {};
for (let i = 0; i < argv.length; i += 2) {
  const [k, v] = [argv[i], argv[i + 1]];
  if (!FLAGS.includes(k)) die(`unknown flag ${k}`);
  if (v === undefined) die(`${k} needs a value`);
  if (k in opt) die(`${k} given twice`);
  opt[k] = v;
}
for (const k of FLAGS) if (!(k in opt)) die(`missing ${k}`);

if (!parseVersion(opt['--version'])) die(`--version '${opt['--version']}' is not X.Y.Z`);
for (const k of ['--sha-arm64', '--sha-x86_64']) {
  if (!/^[0-9a-f]{64}$/.test(opt[k])) die(`${k} is not 64 lower-case hex digits`);
}
for (const k of ['--min-arm64', '--min-x86_64']) {
  if (!Object.hasOwn(MACOS_NAMES, opt[k])) {
    die(`${k} '${opt[k]}' is not one of ${Object.keys(MACOS_NAMES).join(', ')}`);
  }
}
if (!/^[a-z0-9]+(\.[a-z0-9-]+)+$/.test(opt['--bundle-id'])) die(`--bundle-id '${opt['--bundle-id']}' is not a bundle id`);

const arm = MACOS_NAMES[opt['--min-arm64']];
const intel = MACOS_NAMES[opt['--min-x86_64']];
const values = {
  VERSION: opt['--version'],
  SHA256_ARM64: opt['--sha-arm64'],
  SHA256_X86_64: opt['--sha-x86_64'],
  BUNDLE_ID: opt['--bundle-id'],
  ARCH_DEPENDS_ON:
    arm === intel
      ? ''
      : `  on_arm do\n    depends_on macos: :${arm}\n  end\n  on_intel do\n    depends_on macos: :${intel}\n  end`,
  DEPENDS_ON: arm === intel ? `  depends_on macos: :${arm}` : '',
};

let template;
try {
  template = readFileSync(opt['--template'], 'utf8');
} catch (e) {
  die(`cannot read the template: ${e.message}`);
}
const found = new Set([...template.matchAll(/@([A-Z0-9_]+)@/g)].map((m) => m[1]));
for (const name of found) if (!PLACEHOLDERS.includes(name)) die(`the template has an unknown placeholder @${name}@`);
for (const name of PLACEHOLDERS) if (!found.has(name)) die(`the template has no @${name}@`);

const lines = template.split('\n');
const out = [];
for (let i = 0; i < lines.length; i++) {
  const whole = /^@(ARCH_DEPENDS_ON|DEPENDS_ON)@$/.exec(lines[i]);
  if (whole) {
    if (values[whole[1]] === '') {
      if (lines[i + 1] === '') i++;
      continue;
    }
    out.push(values[whole[1]]);
    continue;
  }
  out.push(lines[i].replace(/@([A-Z0-9_]+)@/g, (_, name) => {
    if (name === 'ARCH_DEPENDS_ON' || name === 'DEPENDS_ON') die(`@${name}@ must be alone on its line`);
    return values[name];
  }));
}
writeFileSync(opt['--out'], out.join('\n'));
process.stdout.write(`render-cask: ${opt['--out']}\n`);
