// `make it`'s driver, scripts/it.sh, and its kill step, tests/it/kill-openconnect.sh (task 016),
// run against fake `docker`, `cargo`, `pgrep` and `sudo` on a temp PATH (`<fakes>:/usr/bin:/bin`),
// so no Docker, Helper or root is needed. Each fake appends one tab-separated line per call
// (`<tool>\t<argv>`) to FAKE_LOG. The fake docker keeps its containers in a state file: `run`
// adds one labelled id, `ps -aq --filter label=ocui-it=1` prints them, `rm -f` removes the ids it
// is given. Behaviour per case comes from FAKE_* variables (see `fakes` below).
// Run: node --test 'scripts/tests/*.test.mjs' (scripts/app-test.sh runs it in `make test`).
import { after, test } from 'node:test';
import assert from 'node:assert/strict';
import { spawn, spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { dirname, join } from 'node:path';
import { chmodSync, existsSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..', '..');
const SCRIPT = join(ROOT, 'scripts', 'it.sh');
const KILL = join(ROOT, 'tests', 'it', 'kill-openconnect.sh');
const LABEL_PS = 'ps -aq --filter label=ocui-it=1';
const temps = [];
after(() => {
  for (const d of temps) rmSync(d, { recursive: true, force: true });
});

function tempDir(prefix) {
  const d = realpathSync(mkdtempSync(join(tmpdir(), prefix)));
  temps.push(d);
  return d;
}

const LOG_LINE = 'printf \'%s\\t%s\\n\' "$(basename "$0")" "$*" >> "$FAKE_LOG"\n';

// docker: info (FAKE_DOCKER_INFO ok|fail|hang), ps, rm, build (FAKE_BUILD_EXIT), run (the first
// FAKE_RUN_FAILS calls fail with 125).
const DOCKER = `#!/bin/bash
${LOG_LINE}state="$FAKE_DIR/containers"; touch "$state"
case "$1" in
info)
	case "\${FAKE_DOCKER_INFO:-ok}" in
	ok) exit 0 ;;
	hang) exec sleep 30.25 ;;
	*) exit 1 ;;
	esac ;;
ps)
	printf 'ps-out\t%s\n' "$(tr '\n' ' ' < "$state" | sed 's/ $//')" >> "$FAKE_LOG"
	cat "$state"; exit 0 ;;
rm)
	shift; [ "$1" = -f ] && shift
	for id in "$@"; do grep -vx "$id" "$state" > "$state.new"; mv "$state.new" "$state"; done; exit 0 ;;
build) exit "\${FAKE_BUILD_EXIT:-0}" ;;
run)
	n=$(cat "$FAKE_DIR/runs" 2>/dev/null || echo 0); n=$((n + 1)); echo "$n" > "$FAKE_DIR/runs"
	if [ "$n" -le "\${FAKE_RUN_FAILS:-0}" ]; then echo "port is already allocated" >&2; exit 125; fi
	id=$(printf 'c%011d' "$n"); echo "$id" >> "$state"; echo "$id"; exit 0 ;;
esac
echo "fake docker: unexpected $*" >&2; exit 99
`;

// cargo: fmt/clippy/test --lib (FAKE_CARGO_CHECK_EXIT), run --bin it-preflight (FAKE_PREFLIGHT_EXIT,
// or FAKE_DISCONNECT_EXIT with --disconnect-own), test --test scenarios (logs the OCUI_IT_* env,
// writes FAKE_SCEN_ID to the run-profiles file, touches FAKE_DIR/scenarios-started, sleeps when
// FAKE_SCEN_HANG is set, exits FAKE_SCEN_EXIT).
const CARGO = `#!/bin/bash
${LOG_LINE}case " $* " in
*" --disconnect-own "*) exit "\${FAKE_DISCONNECT_EXIT:-0}" ;;
*" --bin it-preflight "*) exit "\${FAKE_PREFLIGHT_EXIT:-0}" ;;
*" --test scenarios "*)
	printf 'env\\t%s %s %s %s\\n' "$OCUI_IT_PORT" "$OCUI_IT_CONTAINER" "$OCUI_IT_KILL" "$OCUI_IT_RUN_PROFILES" >> "$FAKE_LOG"
	[ -z "\${FAKE_SCEN_ID:-}" ] || echo "$FAKE_SCEN_ID" >> "$OCUI_IT_RUN_PROFILES"
	touch "$FAKE_DIR/scenarios-started"
	[ -z "\${FAKE_SCEN_HANG:-}" ] || sleep 1000
	exit "\${FAKE_SCEN_EXIT:-0}" ;;
*) exit "\${FAKE_CARGO_CHECK_EXIT:-0}" ;;
esac
`;

const PGREP = `#!/bin/bash\n${LOG_LINE}exit "\${FAKE_PGREP_EXIT:-1}"\n`;

// sudo: the FAKE_SUDO_FAIL_AT-th call (1-based) exits 1; the rest exit 0.
const SUDO = `#!/bin/bash
${LOG_LINE}n=$(cat "$FAKE_DIR/sudos" 2>/dev/null || echo 0); n=$((n + 1)); echo "$n" > "$FAKE_DIR/sudos"
[ "$n" = "\${FAKE_SUDO_FAIL_AT:-0}" ] && exit 1
exit 0
`;

function fakes({ docker = true, leftovers = [] } = {}) {
  const dir = tempDir('ocui-it-fakes-');
  const tools = { cargo: CARGO, pgrep: PGREP, sudo: SUDO };
  if (docker) tools.docker = DOCKER;
  for (const [name, body] of Object.entries(tools)) {
    writeFileSync(join(dir, name), body);
    chmodSync(join(dir, name), 0o755);
  }
  writeFileSync(join(dir, 'containers'), leftovers.map((id) => `${id}\n`).join(''));
  const log = join(dir, 'log');
  writeFileSync(log, '');
  const openconnect = join(dir, 'openconnect');
  writeFileSync(openconnect, '#!/bin/sh\n');
  chmodSync(openconnect, 0o755);
  const env = {
    HOME: process.env.HOME,
    PATH: `${dir}:/usr/bin:/bin`,
    TMPDIR: tempDir('ocui-it-tmp-'),
    FAKE_DIR: dir,
    FAKE_LOG: log,
  };
  // Every logged call; `calls` drops the fake ps's own output lines (`ps-out`).
  const rawCalls = () =>
    readFileSync(log, 'utf8')
      .split('\n')
      .filter(Boolean)
      .map((l) => {
        const [tool, argv] = l.split('\t');
        return { tool, argv };
      });
  const calls = () => rawCalls().filter((c) => c.tool !== 'ps-out');
  const containers = () => readFileSync(join(dir, 'containers'), 'utf8').split('\n').filter(Boolean);
  return { dir, env, calls, rawCalls, containers, openconnect };
}

// The default deadline is 5 s: a fresh fake's first exec can take over 1 s on a loaded Mac; the
// hang row passes its own 1 s.
function runIt(f, extraEnv = {}, args = ['--openconnect', f.openconnect, '--docker-timeout', '5']) {
  const r = spawnSync('bash', [SCRIPT, ...args], { cwd: ROOT, env: { ...f.env, ...extraEnv }, encoding: 'utf8' });
  return { code: r.status, out: r.stdout, err: r.stderr };
}

const line = (c) => `${c.tool} ${c.argv}`;
const hasDockerRun = (calls) => calls.some((c) => c.tool === 'docker' && c.argv.startsWith('run '));

// G2, replayed from the log (`f.rawCalls()`): each `docker ps` carries the label filter, and each
// `docker rm -f <ids>` removes exactly the ids the label-filtered `ps` just before it printed.
function assertRmOnlyLabelled(raw) {
  let printed = null;
  for (const c of raw) {
    if (c.tool === 'ps-out') printed = c.argv;
    if (c.tool !== 'docker') continue;
    assert.ok(!c.argv.startsWith('ps') || c.argv === LABEL_PS, `ps without the label filter: ${c.argv}`);
    if (c.argv.startsWith('rm ')) {
      assert.ok(printed !== null && printed !== '', `rm without a label ps listing ids: ${c.argv}`);
      assert.equal(c.argv, `rm -f ${printed}`);
      printed = null;
    }
  }
}

// ---- prerequisites (AC2, §13 l2): exit 2, the fix named, no container started -----------------

test('docker not on PATH → exit 2, names Docker Desktop, no docker run', () => {
  const f = fakes({ docker: false });
  const r = runIt(f);
  assert.equal(r.code, 2, r.err);
  assert.match(r.err, /install Docker Desktop/);
  assert.ok(!hasDockerRun(f.calls()));
  assert.ok(!f.calls().some((c) => c.tool === 'cargo'), 'nothing built');
});

test('docker info hangs → exit 2 within the timeout, the probe killed', () => {
  const f = fakes();
  const t0 = Date.now();
  const r = runIt(f, { FAKE_DOCKER_INFO: 'hang' }, ['--openconnect', f.openconnect, '--docker-timeout', '1']);
  const took = Date.now() - t0;
  assert.equal(r.code, 2, r.err);
  assert.match(r.err, /start Docker Desktop/);
  assert.ok(took < 5000, `took ${took} ms`);
  assert.ok(!hasDockerRun(f.calls()));
  const left = spawnSync('pgrep', ['-f', 'sleep 30.25'], { encoding: 'utf8' });
  assert.equal(left.status, 1, `a hung docker info is still running: ${left.stdout}`);
});

test('docker info fails → exit 2', () => {
  const f = fakes();
  const r = runIt(f, { FAKE_DOCKER_INFO: 'fail' });
  assert.equal(r.code, 2, r.err);
  assert.match(r.err, /start Docker Desktop/);
  assert.ok(!hasDockerRun(f.calls()));
});

test('pinned openconnect absent or not executable → exit 2, make helper-install', () => {
  for (const make of [(p) => p, (p) => (writeFileSync(p, 'x'), chmodSync(p, 0o644), p)]) {
    const f = fakes();
    const path = make(join(f.dir, 'missing-openconnect'));
    const r = runIt(f, {}, ['--openconnect', path]);
    assert.equal(r.code, 2, r.err);
    assert.match(r.err, /make helper-install/);
    assert.ok(!hasDockerRun(f.calls()));
  }
});

test('the Agent running → exit 2, quit OpenConnect UI; an odd pgrep status → exit 2 naming it', () => {
  let f = fakes();
  let r = runIt(f, { FAKE_PGREP_EXIT: '0' });
  assert.equal(r.code, 2, r.err);
  assert.match(r.err, /quit OpenConnect UI/);
  assert.ok(!hasDockerRun(f.calls()));
  f = fakes();
  r = runIt(f, { FAKE_PGREP_EXIT: '2' });
  assert.equal(r.code, 2, r.err);
  assert.match(r.err, /pgrep exited 2/);
  assert.ok(!hasDockerRun(f.calls()));
});

test('a crates/it lint or unit-test failure → exit 1, no container', () => {
  const f = fakes();
  const r = runIt(f, { FAKE_CARGO_CHECK_EXIT: '101' });
  assert.equal(r.code, 1, r.err);
  assert.ok(!hasDockerRun(f.calls()));
});

test('Helper ping fails → exit 2, make helper-install, no docker build or run', () => {
  const f = fakes();
  const r = runIt(f, { FAKE_PREFLIGHT_EXIT: '3' });
  assert.equal(r.code, 2, r.err);
  assert.match(r.err, /not installed or not answering: run make helper-install/);
  assert.ok(!f.calls().some((c) => c.tool === 'docker' && /^(build|run) /.test(c.argv)));
});

test('Helper busy (not Idle) → refuses, exit 2', () => {
  const f = fakes();
  const r = runIt(f, { FAKE_PREFLIGHT_EXIT: '4' });
  assert.equal(r.code, 2, r.err);
  assert.match(r.err, /the Helper is not Idle/);
  assert.ok(!hasDockerRun(f.calls()));
});

test('an unknown preflight status refuses (default branch)', () => {
  const f = fakes();
  const r = runIt(f, { FAKE_PREFLIGHT_EXIT: '7' });
  assert.equal(r.code, 2, r.err);
  assert.match(r.err, /Helper preflight failed \(exit 7\)/);
  assert.ok(!hasDockerRun(f.calls()));
});

test('sudo -v fails → exit 2, no container', () => {
  const f = fakes();
  const r = runIt(f, { FAKE_SUDO_FAIL_AT: '1' });
  assert.equal(r.code, 2, r.err);
  assert.match(r.err, /sudo is needed/);
  assert.ok(!hasDockerRun(f.calls()));
});

test('usage errors → exit 2', () => {
  const f = fakes();
  for (const args of [
    ['--foo'],
    [],
    ['--openconnect', f.openconnect, '--docker-timeout', '0'],
    ['--openconnect', f.openconnect, '--docker-timeout', '61'],
    ['--openconnect', f.openconnect, '--docker-timeout', 'x'],
    ['--openconnect', 'relative/openconnect'],
    ['--openconnect'],
  ]) {
    const r = runIt(f, {}, args);
    assert.equal(r.code, 2, `${args.join(' ')}: ${r.err}`);
    assert.match(r.err, /usage:/, args.join(' '));
  }
  assert.deepEqual(f.calls(), []);
});

// Review r1 F1 sibling (the same bracket-range class) and note N1: the digits are named one by
// one, at most two, read in base 10, then 1..60; every shape is defined here.
test('--docker-timeout: non-ASCII digits, more than two digits or out of range → usage, exit 2', () => {
  const f = fakes();
  const utf8 = { LC_ALL: 'en_US.UTF-8', LANG: 'en_US.UTF-8' };
  for (const t of ['\u0663', '\uff15', '1\u0663', '100', '005', '000000000000000000005', '00', '-1', '+5', ' 5', '1e1', '0x5']) {
    for (const env of [{}, utf8]) {
      const r = runIt(f, env, ['--openconnect', f.openconnect, '--docker-timeout', t]);
      assert.equal(r.code, 2, `${JSON.stringify(t)} ${JSON.stringify(env)}: ${r.err}`);
      assert.match(r.err, /usage:/, JSON.stringify(t));
    }
  }
  assert.deepEqual(f.calls(), []);
});

test('--docker-timeout 08, 09 and 60 are read in base 10 and accepted', () => {
  for (const t of ['08', '09', '60', '1']) {
    const f = fakes();
    const r = runIt(f, {}, ['--openconnect', f.openconnect, '--docker-timeout', t]);
    assert.equal(r.code, 0, `${t}: ${r.err}`);
  }
});

// ---- the run ----------------------------------------------------------------------------------

test('happy path: the call order, the run flags and the scenario env', () => {
  const f = fakes();
  const r = runIt(f);
  assert.equal(r.code, 0, r.err);
  const calls = f.calls().map(line);
  const kill = join(ROOT, 'tests', 'it', 'kill-openconnect.sh');
  const runCall = calls.find((c) => c.startsWith('docker run '));
  const port = /-p 127\.0\.0\.1:(\d+):443\/tcp/.exec(runCall)[1];
  assert.ok(Number(port) >= 20000 && Number(port) < 60000, port);
  const env = calls.find((c) => c.startsWith('env '));
  const [, envPort, envId, envKill, envProfiles] = env.split(' ');
  const it = '--locked --manifest-path crates/it/Cargo.toml --target-dir target/it';
  assert.deepEqual(calls, [
    'docker info',
    'pgrep -x agent',
    'cargo fmt --manifest-path crates/it/Cargo.toml --check',
    `cargo clippy ${it} --all-targets -- -D warnings`,
    `cargo test ${it} --lib --test preflight_cli`,
    `cargo run -q ${it} --bin it-preflight`,
    'sudo -v',
    `docker ${LABEL_PS}`,
    'docker build -t ocui-it-ocserv:local tests/it/ocserv',
    `docker run -d --label ocui-it=1 --cap-add NET_ADMIN --device /dev/net/tun -p 127.0.0.1:${port}:443/tcp ocui-it-ocserv:local`,
    'sudo -v',
    `cargo test ${it} --test scenarios -- --test-threads=1`,
    env,
    'sudo -k',
    `docker ${LABEL_PS}`,
    'docker rm -f c00000000001',
  ]);
  assert.equal(envPort, port);
  assert.equal(envId, 'c00000000001');
  assert.equal(envKill, kill);
  assert.ok(envProfiles.startsWith(join(f.env.TMPDIR, 'ocui-it.')), envProfiles);
  assert.ok(!existsSync(dirname(envProfiles)), 'the run-profiles dir is removed');
  assert.deepEqual(f.containers(), []);
  assertRmOnlyLabelled(f.rawCalls());
});

test('a failing scenario: own Tunnel disconnected, then the container removed; exit 1', () => {
  const f = fakes();
  const r = runIt(f, { FAKE_SCEN_EXIT: '101', FAKE_SCEN_ID: '11111111-1111-4111-8111-111111111111' });
  assert.equal(r.code, 1, r.err);
  const calls = f.calls().map(line);
  const tail = calls.slice(-3);
  assert.match(tail[0], /^cargo run -q .* --bin it-preflight -- --disconnect-own \/.+\/run-profiles$/);
  assert.equal(tail[1], `docker ${LABEL_PS}`);
  assert.equal(tail[2], 'docker rm -f c00000000001');
  assert.deepEqual(f.containers(), []);
  assertRmOnlyLabelled(f.rawCalls());
});

test('a failing cleanup disconnect is reported and the container is still removed', () => {
  const f = fakes();
  const r = runIt(f, { FAKE_SCEN_EXIT: '101', FAKE_SCEN_ID: '11111111-1111-4111-8111-111111111111', FAKE_DISCONNECT_EXIT: '4' });
  assert.equal(r.code, 1, r.err);
  assert.match(r.err, /disconnect-own exited 4/);
  assert.match(r.err, /start OpenConnect UI and Disconnect, or run make helper-install/);
  assert.equal(line(f.calls().at(-1)), 'docker rm -f c00000000001');
  assertRmOnlyLabelled(f.rawCalls());
});

async function interrupt(signal, expected) {
  const f = fakes();
  const child = spawn('bash', [SCRIPT, '--openconnect', f.openconnect], {
    cwd: ROOT,
    env: { ...f.env, FAKE_SCEN_HANG: '1', FAKE_SCEN_ID: '11111111-1111-4111-8111-111111111111' },
    detached: true,
    stdio: ['ignore', 'pipe', 'pipe'],
  });
  let err = '';
  child.stderr.on('data', (d) => (err += d));
  const done = new Promise((resolve) => child.on('exit', (code, sig) => resolve({ code, sig })));
  const started = join(f.dir, 'scenarios-started');
  for (let i = 0; i < 400 && !existsSync(started); i += 1) await new Promise((res) => setTimeout(res, 25));
  assert.ok(existsSync(started), 'the scenarios never started');
  process.kill(-child.pid, signal);
  const { code } = await done;
  assert.equal(code, expected, err);
  const calls = f.calls().map(line);
  const di = calls.findIndex((c) => c.includes('--disconnect-own'));
  const ri = calls.lastIndexOf('docker rm -f c00000000001');
  assert.ok(di >= 0 && ri > di, calls.join('\n'));
  assert.deepEqual(f.containers(), []);
  assertRmOnlyLabelled(f.rawCalls());
  return f;
}

test('Ctrl-C (SIGINT to the process group) during the scenarios → exit 130, cleanup', () => interrupt('SIGINT', 130));
test('SIGTERM to the process group during the scenarios → exit 143, cleanup', () => interrupt('SIGTERM', 143));

test('the second sudo -v fails → exit 1, no scenarios, container removed', () => {
  const f = fakes();
  const r = runIt(f, { FAKE_SUDO_FAIL_AT: '2' });
  assert.equal(r.code, 1, r.err);
  assert.match(r.err, /sudo/);
  assert.ok(!f.calls().some((c) => c.argv.includes('--test scenarios')));
  assert.deepEqual(f.containers(), []);
  assertRmOnlyLabelled(f.rawCalls());
});

test('a failed image build → exit 1, no run, no disconnect, cleanup ps', () => {
  const f = fakes();
  const r = runIt(f, { FAKE_BUILD_EXIT: '1' });
  assert.equal(r.code, 1, r.err);
  const calls = f.calls().map(line);
  assert.ok(!hasDockerRun(f.calls()));
  assert.ok(!calls.some((c) => c.includes('--disconnect-own')));
  assert.equal(calls.at(-1), `docker ${LABEL_PS}`);
  assertRmOnlyLabelled(f.rawCalls());
});

test('a failed docker run retries on a new port; five failures → exit 1', () => {
  let f = fakes();
  let r = runIt(f, { FAKE_RUN_FAILS: '1' });
  assert.equal(r.code, 0, r.err);
  const ports = f
    .calls()
    .filter((c) => c.tool === 'docker' && c.argv.startsWith('run '))
    .map((c) => /127\.0\.0\.1:(\d+):443/.exec(c.argv)[1]);
  assert.equal(ports.length, 2);
  assert.notEqual(ports[0], ports[1]);
  f = fakes();
  r = runIt(f, { FAKE_RUN_FAILS: '5' });
  assert.equal(r.code, 1, r.err);
  const calls = f.calls().map(line);
  assert.equal(calls.filter((c) => c.startsWith('docker run ')).length, 5);
  // cleanup after each failed run: a label ps follows every run
  calls.forEach((c, i) => {
    if (c.startsWith('docker run ')) assert.equal(calls[i + 1], `docker ${LABEL_PS}`);
  });
  assert.ok(!calls.some((c) => c.includes('--test scenarios')));
  assertRmOnlyLabelled(f.rawCalls());
});

test('leftovers are removed by label before the build', () => {
  const f = fakes({ leftovers: ['aaa', 'bbb'] });
  const r = runIt(f);
  assert.equal(r.code, 0, r.err);
  const calls = f.calls().map(line);
  const rm = calls.indexOf('docker rm -f aaa bbb');
  assert.ok(rm >= 0 && rm < calls.indexOf('docker build -t ocui-it-ocserv:local tests/it/ocserv'), calls.join('\n'));
  assert.equal(calls[rm - 1], `docker ${LABEL_PS}`);
  assertRmOnlyLabelled(f.rawCalls());
});

// ---- sudo -k (review r1-sec N1): every exit after a granted `sudo -v` ends sudo's timestamp ----

// Exactly one `sudo -k`, after the last `sudo -v`; after it only the cleanup's own calls.
function assertSudoK(f) {
  const calls = f.calls().map(line);
  const k = calls.filter((c) => c === 'sudo -k');
  assert.equal(k.length, 1, calls.join('\n'));
  const ki = calls.indexOf('sudo -k');
  assert.ok(ki > calls.lastIndexOf('sudo -v'), calls.join('\n'));
  for (const c of calls.slice(ki + 1)) {
    assert.ok(c.includes('--disconnect-own') || c === `docker ${LABEL_PS}` || c.startsWith('docker rm -f '), c);
  }
}

const SUDO_K_PATHS = [
  ['happy path', {}, 0],
  ['a failing scenario', { FAKE_SCEN_EXIT: '101', FAKE_SCEN_ID: '11111111-1111-4111-8111-111111111111' }, 1],
  ['the second sudo -v fails', { FAKE_SUDO_FAIL_AT: '2' }, 1],
  ['the image build fails', { FAKE_BUILD_EXIT: '1' }, 1],
  ['five failed docker runs', { FAKE_RUN_FAILS: '5' }, 1],
  ['the temp dir cannot be made', { TMPDIR: '/nonexistent-ocui-it/tmp' }, 1],
];

for (const [name, env, code] of SUDO_K_PATHS) {
  test(`sudo -k on exit after sudo -v: ${name}`, () => {
    const f = fakes();
    const r = runIt(f, env);
    assert.equal(r.code, code, r.err);
    assertSudoK(f);
  });
}

test('sudo -k on exit after sudo -v: SIGINT', async () => assertSudoK(await interrupt('SIGINT', 130)));
test('sudo -k on exit after sudo -v: SIGTERM', async () => assertSudoK(await interrupt('SIGTERM', 143)));

for (const [name, env] of [
  ['the first sudo -v fails', { FAKE_SUDO_FAIL_AT: '1' }],
  ['the Helper is busy', { FAKE_PREFLIGHT_EXIT: '4' }],
]) {
  test(`no sudo -k before a granted sudo -v: ${name}`, () => {
    const f = fakes();
    const r = runIt(f, env);
    assert.equal(r.code, 2, r.err);
    assert.ok(!f.calls().some((c) => line(c) === 'sudo -k'), f.calls().map(line).join('\n'));
  });
}

// ---- the kill step (G5) -----------------------------------------------------------------------

// `f` may be shared across calls (its log is emptied first): fresh fakes cost a first exec each.
function runKill(arg, localeEnv = {}, f = fakes()) {
  writeFileSync(f.env.FAKE_LOG, '');
  const r = spawnSync('bash', [KILL, arg], { env: { ...f.env, ...localeEnv }, encoding: 'utf8' });
  return { code: r.status, err: r.stderr, calls: f.calls() };
}

test('kill-openconnect sends SIGKILL with the anchored, escaped pattern', () => {
  const r = runKill('/Library/PrivilegedHelperTools/dev.ofsazib.openconnect-ui.openconnect');
  assert.equal(r.code, 0, r.err);
  assert.deepEqual(r.calls.map(line), [
    'sudo -n pkill -KILL -f ^/Library/PrivilegedHelperTools/dev\\.ofsazib\\.openconnect-ui\\.openconnect( |$)',
  ]);
});

test('kill-openconnect refuses a path outside A-Za-z0-9/._- or not absolute', () => {
  for (const bad of ['/a b', '/a;b', '/a*b', '/a$b', '/a|b', 'rel/x', '', '/a\nb', '/a\tb', '/a\u0001b', '/a\u007fb']) {
    const r = runKill(bad);
    assert.equal(r.code, 2, JSON.stringify(bad));
    assert.deepEqual(r.calls, [], JSON.stringify(bad));
  }
});

// Review r1 F1: bash bracket ranges follow the caller's locale, so `A-Za-z` once let `é` through
// under a UTF-8 locale. The allowed bytes are now named one by one and the script runs LC_ALL=C;
// every shape and locale below is defined here.
const LOCALES = [
  ['no locale', {}],
  ['LC_ALL=C', { LC_ALL: 'C' }],
  ['LC_ALL=en_US.UTF-8', { LC_ALL: 'en_US.UTF-8', LANG: 'en_US.UTF-8' }],
  ['LANG=en_US.UTF-8', { LANG: 'en_US.UTF-8' }],
  ['LC_CTYPE=en_US.UTF-8', { LC_CTYPE: 'en_US.UTF-8', LC_COLLATE: 'en_US.UTF-8' }],
  ['LC_ALL=de_DE.UTF-8', { LC_ALL: 'de_DE.UTF-8' }],
];
const NON_ASCII = ['/Library/\u00e9.openconnect', '/a\u00c0b', '/\u00df', '/\u01c5', '/\uff41', '/\u0663', '/a\u00a0b', '/a\u2010b'];
const ALLOWED = new Set('ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789/._-');

for (const [name, env] of LOCALES) {
  test(`kill-openconnect refuses a non-ASCII path under ${name}`, () => {
    const f = fakes();
    for (const bad of NON_ASCII) {
      const r = runKill(bad, env, f);
      assert.equal(r.code, 2, `${JSON.stringify(bad)}: ${r.err}`);
      assert.deepEqual(r.calls, [], JSON.stringify(bad));
    }
  });

  test(`kill-openconnect refuses a raw non-UTF-8 byte under ${name}`, () => {
    const f = fakes();
    const r = spawnSync('bash', ['-c', 'exec bash "$0" "$(printf \'/a\\377b\')"', KILL], {
      env: { ...f.env, ...env },
      encoding: 'utf8',
    });
    assert.equal(r.status, 2, r.stderr);
    assert.deepEqual(f.calls(), []);
  });
}

for (const [name, env] of [LOCALES[1], LOCALES[2]]) {
  test(`kill-openconnect printable-ASCII sweep under ${name}: only -./0-9A-Z_a-z pass`, () => {
    const f = fakes();
    for (let b = 0x20; b <= 0x7e; b += 1) {
      const c = String.fromCharCode(b);
      const path = `/a${c}b`;
      const r = runKill(path, env, f);
      if (ALLOWED.has(c)) {
        assert.equal(r.code, 0, `${JSON.stringify(path)}: ${r.err}`);
        assert.deepEqual(r.calls.map(line), [`sudo -n pkill -KILL -f ^${path.replaceAll('.', '\\.')}( |$)`]);
      } else {
        assert.equal(r.code, 2, JSON.stringify(path));
        assert.deepEqual(r.calls, [], JSON.stringify(path));
      }
    }
  });
}
