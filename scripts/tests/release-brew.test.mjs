// Task 034.01 Part D, §8b Guard 4: scripts/release/brew-current.mjs against a stub `brew` first on
// PATH that answers from files the test writes and records each argv (and the dependents-check
// variable of each call). Task 034.03 (S1-S6): the formula snapshot it writes to
// $RUNNER_TEMP/$OCUI_BREW_SNAPSHOT, and release.yml's wiring of it.
// Run: node --test 'scripts/tests/*.test.mjs' (scripts/app-test.sh runs it in `make test`).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { dirname, join } from 'node:path';
import { chmodSync, existsSync, lstatSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..', '..');
const SCRIPT = join(ROOT, 'scripts/release/brew-current.mjs');

// The stub: `<argv> | NIDC=<HOMEBREW_NO_INSTALLED_DEPENDENTS_CHECK> | NAU=<HOMEBREW_NO_AUTO_UPDATE>`
// to $STUB/calls; `<word>-fail` makes that subcommand exit 1; `deps` → $STUB/deps; `outdated` →
// $STUB/outdated.json; `upgrade` marks $STUB/upgraded; `info` → $STUB/info-after.json once
// upgraded (when it exists), else $STUB/info.json; from its second call on, $STUB/info-second.json
// when that exists.
const STUB = `#!/bin/bash
printf '%s | NIDC=%s | NAU=%s\\n' "$*" "\${HOMEBREW_NO_INSTALLED_DEPENDENTS_CHECK:-}" "\${HOMEBREW_NO_AUTO_UPDATE:-}" >> "$STUB/calls"
[ -e "$STUB/$1-fail" ] && { echo "Error: $1 failed" >&2; exit 1; }
case $1 in
  update | install) exit 0 ;;
  deps) cat "$STUB/deps" ;;
  outdated) cat "$STUB/outdated.json" ;;
  upgrade) : > "$STUB/upgraded" ;;
  info) if [ -e "$STUB/info-seen" ] && [ -e "$STUB/info-second.json" ]; then cat "$STUB/info-second.json"; elif [ -e "$STUB/upgraded" ] && [ -e "$STUB/info-after.json" ]; then cat "$STUB/info-after.json"; else cat "$STUB/info.json"; fi; : > "$STUB/info-seen" ;;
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

/**
 * Runs brew-current. `snapshot`: OCUI_BREW_SNAPSHOT (unset when undefined); `runnerTemp`: RUNNER_TEMP
 * (default `<dir>/rt`, created; `null` unset); `before(rt)` runs before the spawn and `after(rt)`
 * after it, both before the temp dir is removed (its result is returned as `seen`).
 */
function run({ files = {}, args = ['openconnect'], snapshot, runnerTemp, before, after } = {}) {
  const dir = mkdtempSync(join(tmpdir(), 'ocui-brew-'));
  const stub = join(dir, 'stub');
  const bin = join(dir, 'bin');
  mkdirSync(stub);
  mkdirSync(bin);
  writeFileSync(join(bin, 'brew'), STUB);
  chmodSync(join(bin, 'brew'), 0o755);
  const defaults = { deps: `${DEPS.join('\n')}\n`, 'outdated.json': outdated([]), 'info.json': info({}) };
  for (const [k, v] of Object.entries({ ...defaults, ...files })) writeFileSync(join(stub, k), v);
  const rt = join(dir, 'rt');
  mkdirSync(rt);
  const env = { PATH: `${bin}:${dirname(process.execPath)}:/usr/bin:/bin`, STUB: stub, GH_TOKEN: `ghs_${'ocuiTestTokenValue'}${'0'.repeat(18)}` };
  if (snapshot !== undefined) env.OCUI_BREW_SNAPSHOT = snapshot;
  const temp = runnerTemp === undefined ? rt : runnerTemp;
  if (temp !== null) env.RUNNER_TEMP = temp;
  let seen;
  try {
    before?.(rt, dir);
    const r = spawnSync('node', [SCRIPT, ...args], { encoding: 'utf8', env });
    const calls = existsSync(join(stub, 'calls')) ? readFileSync(join(stub, 'calls'), 'utf8').trim().split('\n') : [];
    seen = after?.(rt, dir);
    return { code: r.status, out: r.stdout, err: r.stderr, calls, seen };
  } finally {
    chmodSync(rt, 0o755);
    rmSync(dir, { recursive: true, force: true });
  }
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

// Task 034.04: --no-update (release.yml: brew-cache.mjs key ran the job's one brew update).
test('N1: --no-update openconnect → the D1 calls without update, same result', () => {
  const r = run({ args: ['--no-update', 'openconnect'], files: { 'outdated.json': outdated(['gnutls', 'libunistring', 'p11-kit']), 'info.json': info(IMAGE), 'info-after.json': info({}) } });
  assert.equal(r.code, 0, r.err);
  assert.deepEqual(r.calls, [
    'install openconnect | NIDC= | NAU=1',
    'deps --formula --installed openconnect | NIDC= | NAU=1',
    `outdated --json=v2 --formula ${LIST} | NIDC= | NAU=1`,
    'upgrade --formula gnutls libunistring p11-kit | NIDC=1 | NAU=1',
    `info --json=v2 --formula ${LIST} | NIDC= | NAU=1`,
  ]);
  assert.equal(r.out, "brew-current: 14 formulae at Homebrew's stable version (3 upgraded)\n");
});

for (const [name, args] of [
  ['--no-update alone', ['--no-update']],
  ['--no-update twice', ['--no-update', '--no-update', 'openconnect']],
  ['--no-update after the formula', ['openconnect', '--no-update']],
  ['--update (not a flag)', ['--update', 'openconnect']],
  ['--no-update with two formulae', ['--no-update', 'openconnect', 'gnutls']],
]) {
  test(`N2: ${name} → exit 2, no brew call`, () => {
    const r = run({ args });
    assert.equal(r.code, 2, r.err);
    assert.equal(r.err, 'usage: node scripts/release/brew-current.mjs [--no-update] <formula>\n');
    assert.deepEqual(r.calls, []);
  });
}

test('D7: no token or secret reaches a brew argv, the output or the snapshot', () => {
  const r = run({
    files: { 'outdated.json': outdated(['gnutls']), 'info-after.json': info({}), 'info.json': info(IMAGE) },
    snapshot: SNAP,
    after: (rt) => readFileSync(join(rt, SNAP), 'utf8'),
  });
  assert.equal(r.code, 0, r.err);
  for (const s of [...r.calls, r.out, r.err, r.seen]) assert.ok(!s.includes('ghs_'), s);
});

// ---- Task 034.03: the formula snapshot. ----

const SNAP = 'brew-snapshot.json';
const SNAP_REFUSED = "brew-current: OCUI_BREW_SNAPSHOT must be a file name of the job's temp dir (RUNNER_TEMP)\n";
/** The snapshot entry of each formula of a brew info document, in brew-current's order. */
const entries = (doc) => {
  const all = JSON.parse(doc).formulae;
  return ['openconnect', ...DEPS].map((n) => {
    const f = all.find((x) => x.name === n);
    return { name: n, license: f.license, versions: { stable: f.versions.stable }, urls: { stable: { url: f.urls?.stable?.url } } };
  });
};
/** info() with a licence and source URL per formula. */
const infoFull = (installed, stableOf = STABLE) =>
  JSON.stringify({
    formulae: JSON.parse(info(installed)).formulae.map((f) => ({ ...f, versions: { stable: stableOf[f.name] }, license: `ocui-lic-${f.name}`, urls: { stable: { url: `https://example.invalid/${f.name}-${stableOf[f.name]}.tar.gz` } } })),
    casks: [],
  });

test('S1: the Intel state with the snapshot set → the checked info answer, 14 entries in order, no temp file left', () => {
  const after = infoFull({});
  const r = run({
    files: { 'outdated.json': outdated(['gnutls', 'libunistring', 'p11-kit']), 'info.json': infoFull(IMAGE), 'info-after.json': after },
    snapshot: SNAP,
    after: (rt) => ({ doc: JSON.parse(readFileSync(join(rt, SNAP), 'utf8')), files: readdirSync(rt), kind: lstatSync(join(rt, SNAP)).isFile() }),
  });
  assert.equal(r.code, 0, r.err);
  assert.equal(r.calls.length, 6, r.calls.join('\n'));
  assert.equal(r.out, "brew-current: 14 formulae at Homebrew's stable version (3 upgraded)\n");
  assert.deepEqual(r.seen.doc, { formulae: entries(after) });
  assert.equal(r.seen.doc.formulae.length, 14);
  assert.deepEqual(r.seen.doc.formulae.find((f) => f.name === 'p11-kit'), { name: 'p11-kit', license: 'ocui-lic-p11-kit', versions: { stable: '0.26.6' }, urls: { stable: { url: 'https://example.invalid/p11-kit-0.26.6.tar.gz' } } });
  assert.deepEqual(r.seen.files, [SNAP]);
  assert.ok(r.seen.kind);
});

test('S2: brew info is asked once; the snapshot holds that answer, not a later one', () => {
  const first = infoFull({});
  const second = infoFull({}, { ...STABLE, 'p11-kit': '0.26.7' });
  const r = run({ files: { 'info.json': first, 'info-second.json': second }, snapshot: SNAP, after: (rt) => JSON.parse(readFileSync(join(rt, SNAP), 'utf8')) });
  assert.equal(r.code, 0, r.err);
  assert.equal(r.calls.filter((c) => c.startsWith('info ')).length, 1, r.calls.join('\n'));
  assert.deepEqual(r.seen, { formulae: entries(first) });
});

test('S3: a stale snapshot, then brew-current failing (below stable) → exit 1 and no snapshot', () => {
  const r = run({
    files: { 'outdated.json': outdated(['gnutls']), 'info.json': info(IMAGE) },
    snapshot: SNAP,
    before: (rt) => writeFileSync(join(rt, SNAP), '{"formulae":[{"name":"openconnect"}]}'),
    after: (rt) => readdirSync(rt),
  });
  assert.equal(r.code, 1, r.out);
  assert.ok(r.err.includes("brew-current: gnutls installed 3.8.13_2, Homebrew's stable is 3.8.14"), r.err);
  assert.deepEqual(r.seen, []);
});

for (const [name, opts] of [
  ['name ../brew-snapshot.json', { snapshot: '../brew-snapshot.json' }],
  ['name /tmp/ocui-q9.json', { snapshot: '/tmp/ocui-q9.json' }],
  ['name a/b.json', { snapshot: 'a/b.json' }],
  ['name ocui-q9.txt', { snapshot: 'ocui-q9.txt' }],
  ['name Ocui.json', { snapshot: 'Ocui.json' }],
  ['name .json', { snapshot: '.json' }],
  ['name -q9.json', { snapshot: '-q9.json' }],
  ['an empty name', { snapshot: '' }],
  ['name brew-snäpshot.json', { snapshot: 'brew-snäpshot.json' }],
  ['a name with a trailing newline', { snapshot: 'brew-snapshot.json\n' }],
  ['RUNNER_TEMP unset', { snapshot: SNAP, runnerTemp: null }],
  ['RUNNER_TEMP relative', { snapshot: SNAP, runnerTemp: 'ocui-rel' }],
  ['RUNNER_TEMP absent', { snapshot: SNAP, runnerTemp: '/nonexistent/ocui-q9' }],
  ['RUNNER_TEMP a file', { snapshot: SNAP, runnerTemp: SCRIPT }],
]) {
  test(`S4: ${name} → exit 2, no brew call`, () => {
    const r = run(opts);
    assert.equal(r.code, 2, r.out);
    assert.equal(r.err, SNAP_REFUSED);
    assert.deepEqual(r.calls, []);
  });
}

test('S5: a symlink at the snapshot path → replaced by a regular file; its target untouched', () => {
  const r = run({
    snapshot: SNAP,
    before: (rt, dir) => {
      writeFileSync(join(dir, 'outside.json'), 'ocui-q9-outside');
      symlinkSync(join(dir, 'outside.json'), join(rt, SNAP));
    },
    after: (rt, dir) => ({ link: lstatSync(join(rt, SNAP)).isSymbolicLink(), file: lstatSync(join(rt, SNAP)).isFile(), outside: readFileSync(join(dir, 'outside.json'), 'utf8') }),
  });
  assert.equal(r.code, 0, r.err);
  assert.deepEqual(r.seen, { link: false, file: true, outside: 'ocui-q9-outside' });
});

test('S5b: a directory at the snapshot path → exit 1 before any brew call, the directory kept', () => {
  const r = run({
    snapshot: SNAP,
    before: (rt) => {
      mkdirSync(join(rt, SNAP));
      writeFileSync(join(rt, SNAP, 'ocui-q9'), 'x');
    },
    after: (rt) => readFileSync(join(rt, SNAP, 'ocui-q9'), 'utf8'),
  });
  assert.equal(r.code, 1, r.out);
  assert.equal(r.err, 'brew-current: cannot write the snapshot\n');
  assert.deepEqual(r.calls, []);
  assert.equal(r.seen, 'x');
});

test('S5c: a stale snapshot that cannot be removed (RUNNER_TEMP 0555) → exit 1 before any brew call', () => {
  const r = run({
    snapshot: SNAP,
    before: (rt) => {
      writeFileSync(join(rt, SNAP), 'ocui-q9-stale');
      writeFileSync(join(rt, 'probe'), 'p');
      chmodSync(rt, 0o555);
      // The removal must really fail here (as root chmod does not stop it): a test, not a skip.
      assert.throws(() => rmSync(join(rt, 'probe')), /EACCES|EPERM/);
    },
    after: (rt) => readFileSync(join(rt, SNAP), 'utf8'),
  });
  assert.equal(r.code, 1, r.out);
  assert.equal(r.err, 'brew-current: cannot write the snapshot\n');
  assert.deepEqual(r.calls, []);
  assert.equal(r.seen, 'ocui-q9-stale');
});

test('S6: release.yml sets the snapshot name for the build job, brew-current runs before the build', () => {
  const PARSE = 'require "yaml"; require "json"; print JSON.generate(YAML.safe_load(File.read(ARGV[0]), permitted_classes: [], permitted_symbols: [], aliases: false))';
  const doc = JSON.parse(execFileSync('/usr/bin/ruby', ['-e', PARSE, join(ROOT, '.github/workflows/release.yml')], { encoding: 'utf8' }));
  const build = doc.jobs.build;
  assert.equal(build.env.OCUI_BREW_SNAPSHOT, SNAP);
  assert.match(build.env.OCUI_BREW_SNAPSHOT, /^[a-z0-9][a-z0-9-]*\.json$/);
  assert.equal(build.env.RUNNER_TEMP, undefined);
  const runs = build.steps.map((st) => st.run ?? '');
  const bc = runs.indexOf('node scripts/release/brew-current.mjs --no-update openconnect');
  const mk = runs.indexOf('make release-adhoc');
  assert.ok(bc >= 0 && mk > bc, runs.join('\n'));
  for (const st of build.steps) {
    assert.equal(st.env?.OCUI_BREW_SNAPSHOT, undefined, st.name);
    assert.equal(st.env?.RUNNER_TEMP, undefined, st.name);
  }
});
