// Task 034.01 Part D, §8b Guard 4: scripts/release/brew-current.mjs against a stub `brew` first on
// PATH that answers from files the test writes and records each argv (and the dependents-check
// variable of each call).
// Run: node --test 'scripts/tests/*.test.mjs' (scripts/app-test.sh runs it in `make test`).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { dirname, join } from 'node:path';
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..', '..');
const SCRIPT = join(ROOT, 'scripts/release/brew-current.mjs');

// The stub: `<argv> | NIDC=<HOMEBREW_NO_INSTALLED_DEPENDENTS_CHECK> | NAU=<HOMEBREW_NO_AUTO_UPDATE>`
// to $STUB/calls; `<word>-fail` makes that subcommand exit 1; `deps` → $STUB/deps; `outdated` →
// $STUB/outdated.json; `upgrade` marks $STUB/upgraded; `info` → $STUB/info-after.json once
// upgraded (when it exists), else $STUB/info.json.
const STUB = `#!/bin/bash
printf '%s | NIDC=%s | NAU=%s\\n' "$*" "\${HOMEBREW_NO_INSTALLED_DEPENDENTS_CHECK:-}" "\${HOMEBREW_NO_AUTO_UPDATE:-}" >> "$STUB/calls"
[ -e "$STUB/$1-fail" ] && { echo "Error: $1 failed" >&2; exit 1; }
case $1 in
  update | install) exit 0 ;;
  deps) cat "$STUB/deps" ;;
  outdated) cat "$STUB/outdated.json" ;;
  upgrade) : > "$STUB/upgraded" ;;
  info) if [ -e "$STUB/upgraded" ] && [ -e "$STUB/info-after.json" ]; then cat "$STUB/info-after.json"; else cat "$STUB/info.json"; fi ;;
  *) echo "stub: unexpected $*" >&2; exit 3 ;;
esac
`;

const DEPS = ['ca-certificates', 'gettext', 'gmp', 'gnutls', 'json-c', 'libidn2', 'libtasn1', 'libtomcrypt', 'libtommath', 'libunistring', 'nettle', 'p11-kit', 'stoken'];
const STABLE = { 'ca-certificates': '2026-11-01', gettext: '1.0', gmp: '6.3.0', gnutls: '3.8.14', 'json-c': '0.18', libidn2: '2.3.8', libtasn1: '4.21.0', libtomcrypt: '1.18.2', libtommath: '1.3.0', libunistring: '1.5', nettle: '4.0', 'p11-kit': '0.26.6', stoken: '0.93', openconnect: '9.21' };
/** The Intel image (034.01 R6): three formulae below Homebrew's stable. */
const IMAGE = { gnutls: '3.8.13_2', 'p11-kit': '0.26.5', libunistring: '1.4.2' };

const info = (installed) =>
  JSON.stringify({
    formulae: Object.entries(STABLE).map(([name, stable]) => ({ name, versions: { stable }, installed: [{ version: installed[name] ?? `${stable}${name === 'libtomcrypt' ? '_1' : name === 'stoken' ? '_2' : ''}` }] })),
    casks: [],
  });
const outdated = (names) => JSON.stringify({ formulae: names.map((name) => ({ name, installed_versions: [IMAGE[name] ?? '0'], current_version: STABLE[name] })), casks: [] });

function run({ files = {}, args = ['openconnect'] } = {}) {
  const dir = mkdtempSync(join(tmpdir(), 'ocui-brew-'));
  const stub = join(dir, 'stub');
  const bin = join(dir, 'bin');
  mkdirSync(stub);
  mkdirSync(bin);
  writeFileSync(join(bin, 'brew'), STUB);
  chmodSync(join(bin, 'brew'), 0o755);
  const defaults = { deps: `${DEPS.join('\n')}\n`, 'outdated.json': outdated([]), 'info.json': info({}) };
  for (const [k, v] of Object.entries({ ...defaults, ...files })) writeFileSync(join(stub, k), v);
  const r = spawnSync('node', [SCRIPT, ...args], {
    encoding: 'utf8',
    env: { PATH: `${bin}:${dirname(process.execPath)}:/usr/bin:/bin`, STUB: stub, GH_TOKEN: `ghs_${'ocuiTestTokenValue'}${'0'.repeat(18)}` },
  });
  const calls = existsSync(join(stub, 'calls')) ? readFileSync(join(stub, 'calls'), 'utf8').trim().split('\n') : [];
  rmSync(dir, { recursive: true, force: true });
  return { code: r.status, out: r.stdout, err: r.stderr, calls };
}

const LIST = `openconnect ${DEPS.join(' ')}`;

test('D1: the Intel image state: the three outdated formulae are upgraded, then all are at stable', () => {
  const r = run({ files: { 'outdated.json': outdated(['gnutls', 'libunistring', 'p11-kit']), 'info.json': info(IMAGE), 'info-after.json': info({}) } });
  assert.equal(r.code, 0, r.err);
  assert.deepEqual(r.calls, [
    'update | NIDC= | NAU=',
    'install openconnect | NIDC= | NAU=1',
    'deps --formula --installed openconnect | NIDC= | NAU=1',
    `outdated --json=v2 --formula ${LIST} | NIDC= | NAU=1`,
    'upgrade --formula gnutls libunistring p11-kit | NIDC=1 | NAU=1',
    `info --json=v2 --formula ${LIST} | NIDC= | NAU=1`,
  ]);
  assert.equal(r.out, "brew-current: 14 formulae at Homebrew's stable version (3 upgraded)\n");
});

test('D2: nothing outdated → no upgrade call', () => {
  const r = run();
  assert.equal(r.code, 0, r.err);
  assert.ok(!r.calls.some((c) => c.startsWith('upgrade')), r.calls.join('\n'));
  assert.equal(r.out, "brew-current: 14 formulae at Homebrew's stable version (0 upgraded)\n");
});

for (const word of ['update', 'install', 'deps', 'outdated', 'upgrade', 'info']) {
  test(`D3: brew ${word} failing → exit 1 naming it`, () => {
    const r = run({ files: { [`${word}-fail`]: '', 'outdated.json': outdated(['gnutls']) } });
    assert.equal(r.code, 1, r.out);
    assert.ok(r.err.includes(`brew-current: brew ${word} failed`), r.err);
  });
}

test('D4: still below stable after the upgrade → exit 1 naming the formula and both versions', () => {
  const r = run({ files: { 'outdated.json': outdated(['gnutls']), 'info.json': info(IMAGE) } });
  assert.equal(r.code, 1, r.out);
  assert.ok(r.err.includes("brew-current: gnutls installed 3.8.13_2, Homebrew's stable is 3.8.14"), r.err);
});

test('D4: the _<revision> suffix is dropped (4.0_1 vs 4.0 passes); the newest installed version counts, compared part by part', () => {
  const doc = JSON.parse(info({ nettle: '4.0_1' }));
  doc.formulae.find((f) => f.name === 'gmp').installed = [{ version: '6.3.0' }, { version: '6.2.1' }];
  doc.formulae.find((f) => f.name === 'gnutls').installed = [{ version: '3.8.9' }, { version: '3.8.14' }];
  const r = run({ files: { 'info.json': JSON.stringify(doc) } });
  assert.equal(r.code, 0, r.err);
});

// D5: names and answers outside the closed grammar / shape.
for (const [name, files, line] of [
  ['a dependency ../evil', { deps: 'gmp\n../evil\n' }, "brew-current: dependency name '../evil' is not a formula name"],
  ['a test-defined name with a space', { deps: 'gmp\nocui q9\n' }, "brew-current: dependency name 'ocui q9' is not a formula name"],
  ['malformed outdated JSON', { 'outdated.json': 'nope' }, 'brew-current: brew outdated answered malformed JSON'],
  ['an outdated name outside the closure', { 'outdated.json': outdated(['ocui-q9']) }, "brew-current: brew outdated named 'ocui-q9', not one of the asked formulae"],
  ['malformed info JSON', { 'info.json': '{"formulae":{}}' }, 'brew-current: brew info answered malformed JSON'],
  ['a formula missing from info', { 'info.json': JSON.stringify({ formulae: JSON.parse(info({})).formulae.filter((f) => f.name !== 'gnutls'), casks: [] }) }, 'brew-current: brew info has no installed gnutls'],
]) {
  test(`D5: ${name} → exit 1`, () => {
    const r = run({ files });
    assert.equal(r.code, 1, r.out);
    assert.ok(r.err.includes(line), r.err);
  });
}

for (const [name, args] of [
  ['Openconnect;rm', ['Openconnect;rm']],
  ['no argument', []],
  ['two arguments', ['openconnect', 'gnutls']],
]) {
  test(`D6: argument ${name} → exit 2, no brew call`, () => {
    const r = run({ args });
    assert.equal(r.code, 2, r.err);
    assert.deepEqual(r.calls, []);
  });
}

test('D7: no token or secret reaches a brew argv or the output', () => {
  const r = run({ files: { 'outdated.json': outdated(['gnutls']), 'info-after.json': info({}), 'info.json': info(IMAGE) } });
  assert.equal(r.code, 0, r.err);
  for (const s of [...r.calls, r.out, r.err]) assert.ok(!s.includes('ghs_'), s);
});
