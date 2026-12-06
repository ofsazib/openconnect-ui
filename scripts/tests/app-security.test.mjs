// The fallback of the scanner exceptions (fix round 2, security F1): `.cargo/audit.toml` and
// `osv-scanner.toml` ignore six advisories of Linux-only crates. If one of those crates reaches
// the macOS graph, `cargo deny check` (a step of `make security`, run here with the repo's
// deny.toml) must fail on it twice over: [bans] deny names the crate, and [advisories] reports
// the advisory even when the crate is a transitive dependency (unmaintained / unsound = "all").
// Each crate is pulled in through the parent the Linux tree uses, so it is never a direct
// dependency of the probe workspace.
// Needs `make security-db` (the advisory database and every crate of Cargo.lock, all targets):
// without it each case is skipped, naming that target.
// The working-tree secret scan cases (task 000.01.05) are described above their section below.
// Run: node --test 'scripts/tests/*.test.mjs' (scripts/app-test.sh runs it in `make test`).
import { after, test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { dirname, join } from 'node:path';
import {
  chmodSync,
  copyFileSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  realpathSync,
  rmSync,
  symlinkSync,
  writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..', '..');
const DB = join(ROOT, '.security-db', 'advisory-dbs');

// [ignored crate, the Linux-tree parent that pulls it in, the advisory the two ignore lists name]
const IGNORED = [
  ['glib', 'gtk', 'RUSTSEC-2024-0429'],
  ['proc-macro-error', 'gtk3-macros', 'RUSTSEC-2024-0370'],
  ['ttf-parser', 'ab_glyph', 'RUSTSEC-2026-0192'],
  ['zvariant', 'zbus', 'RUSTSEC-2026-0370'],
  ['zbus_names', 'zbus', 'RUSTSEC-2026-0371'],
  ['zvariant_derive', 'zvariant', 'RUSTSEC-2026-0372'],
];

function run(cmd, args) {
  const r = spawnSync(cmd, args, { cwd: ROOT, encoding: 'utf8' });
  return { code: r.status, out: `${r.stdout}${r.stderr}` };
}

// Versions from Cargo.lock (every target), so the probe follows lockfile updates.
function lockedVersions() {
  const r = spawnSync('cargo', ['metadata', '--format-version', '1', '--locked', '--offline'], {
    cwd: ROOT,
    encoding: 'utf8',
    maxBuffer: 64 * 1024 * 1024,
  });
  if (r.status !== 0) return null;
  const versions = new Map();
  for (const p of JSON.parse(r.stdout).packages) versions.set(p.name, p.version);
  return versions;
}

// A one-package workspace depending on `dep = "=version"`, resolved against a copy of Cargo.lock.
function probeWorkspace(dep, version) {
  const dir = mkdtempSync(join(tmpdir(), 'ocui-deny-'));
  mkdirSync(join(dir, 'src'));
  writeFileSync(join(dir, 'src', 'lib.rs'), '');
  writeFileSync(
    join(dir, 'Cargo.toml'),
    `[package]\nname = "probe"\nversion = "0.0.0"\nedition = "2021"\npublish = false\nlicense = "MIT"\n\n` +
      `[workspace]\n\n[dependencies]\n${dep} = "=${version}"\n`,
  );
  copyFileSync(join(ROOT, 'Cargo.lock'), join(dir, 'Cargo.lock'));
  return dir;
}

// The repo's deny.toml on the probe; cwd is the repo root, so its db-path resolves.
function denyCheck(dir) {
  return run('cargo', [
    'deny', '--offline', '--manifest-path', join(dir, 'Cargo.toml'), '--config', 'deny.toml', 'check', 'bans', 'advisories',
  ]);
}

const missing = existsSync(DB) ? null : 'no advisory database: run make security-db';
const versions = missing ? null : lockedVersions();
const skip = missing ?? (versions ? false : 'Cargo.lock crates not all cached: run make security-db');

for (const [crate, parent, advisory] of IGNORED) {
  test(`${crate} in the macOS graph (through ${parent}) fails cargo deny: banned and ${advisory}`, { skip }, () => {
    const version = versions.get(parent);
    assert.ok(version, `${parent} is not in Cargo.lock`);
    const dir = probeWorkspace(parent, version);
    try {
      const r = denyCheck(dir);
      assert.notEqual(r.code, 0, r.out);
      assert.match(r.out, new RegExp(`crate '${crate} = [^']+' is explicitly banned`), r.out);
      assert.ok(r.out.includes(advisory), `${advisory} not reported:\n${r.out}`);
      assert.match(r.out, /bans FAILED/);
      assert.match(r.out, /advisories FAILED/);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
}

// Green side: a crate of the real macOS graph passes both checks with the same probe.
test('a macOS-graph crate (serde) passes cargo deny bans and advisories', { skip }, () => {
  const dir = probeWorkspace('serde', versions.get('serde'));
  try {
    const r = denyCheck(dir);
    assert.equal(r.code, 0, r.out);
    assert.match(r.out, /advisories ok, bans ok/);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

// ---------------------------------------------------------------------------------------------
// The working-tree secret scan (`bash scripts/app-security.sh worktree`, task 000.01.05): it
// copies the entries `git ls-files --cached --others --exclude-standard` lists that exist on disk
// into a temp directory and runs `gitleaks dir` there. Each case is a temp git repo holding the
// repo's real .gitignore and .gitleaks.toml, so the skip list under test is the real one. The fake
// key is joined at runtime, so this source matches no gitleaks rule. Cases that need the real
// gitleaks skip, naming `make host-tools`, when it is not on PATH; the shim cases never skip.

const SCRIPT = join(ROOT, 'scripts', 'app-security.sh');
const KEY = 'AKIA' + 'QYLPMN3K7RZ2VXWB'; // rule aws-access-token
const SECRET = `aws_key = "${KEY}"\n`;
const hasGitleaks = spawnSync('gitleaks', ['version'], { encoding: 'utf8' }).status === 0;
const needGitleaks = hasGitleaks ? false : 'gitleaks is not on PATH: run make host-tools';
const temps = [];
after(() => {
  for (const d of temps) rmSync(d, { recursive: true, force: true });
});

function tempDir(prefix) {
  const d = realpathSync(mkdtempSync(join(tmpdir(), prefix)));
  temps.push(d);
  return d;
}

// A git config with no global, system or XDG excludes, and a private TMPDIR for the scan's copy.
function scanEnv(extra = {}) {
  return {
    ...process.env,
    GIT_CONFIG_GLOBAL: '/dev/null',
    GIT_CONFIG_NOSYSTEM: '1',
    XDG_CONFIG_HOME: tempDir('ocui-xdg-'),
    TMPDIR: tempDir('ocui-scan-tmp-'),
    ...extra,
  };
}

function git(cwd, args) {
  const r = spawnSync('git', args, { cwd, encoding: 'utf8', env: scanEnv() });
  assert.equal(r.status, 0, `git ${args.join(' ')}: ${r.stderr}`);
  return r.stdout;
}

function tempRepo({ config = true } = {}) {
  const repo = tempDir('ocui-repo-');
  git(repo, ['init', '-q']);
  if (config) {
    copyFileSync(join(ROOT, '.gitignore'), join(repo, '.gitignore'));
    copyFileSync(join(ROOT, '.gitleaks.toml'), join(repo, '.gitleaks.toml'));
  }
  return repo;
}

// Writes `rel` (with the key unless `content` is given); `track` adds it to the index (-f).
function plant(repo, rel, { track = false, content = SECRET } = {}) {
  mkdirSync(dirname(join(repo, rel)), { recursive: true });
  writeFileSync(join(repo, rel), content);
  if (track) git(repo, ['add', '-f', '--', rel]);
}

function scan(cwd, env = scanEnv(), sub = 'worktree') {
  const r = spawnSync('bash', [SCRIPT, sub], { cwd, env, encoding: 'utf8' });
  return { code: r.status, out: `${r.stdout}${r.stderr}`, stdout: r.stdout, stderr: r.stderr, env };
}

function assertFails(r, file) {
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /RuleID:\s+aws-access-token/, r.out);
  assert.ok(r.out.includes('leaks found: 1'), r.out);
  if (file) assert.match(r.out, new RegExp(`File:\\s+${file.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}\\n`), r.out);
}

function assertPasses(r) {
  assert.equal(r.code, 0, r.out);
  assert.ok(r.out.includes('no leaks found'), r.out);
}

// The scan's copy lives under the private TMPDIR (ocui-gitleaks.*); it is gone once the scan returns.
function assertCopyRemoved(env) {
  assert.deepEqual(readdirSync(env.TMPDIR), []);
}

// Shims for the four tools `run` calls (gitleaks, cargo, osv-scanner, semgrep): gitleaks logs `<cwd>\t<argv>` and, for `dir`, the NUL list of
// files and links in its cwd (SHIM_FIND); exit codes from SHIM_DIR_EXIT / SHIM_GIT_EXIT.
function shims() {
  const dir = tempDir('ocui-shims-');
  const log = join(dir, 'gitleaks.log');
  const found = join(dir, 'found.bin');
  writeFileSync(
    join(dir, 'gitleaks'),
    '#!/bin/bash\nprintf \'%s\\t%s\\n\' "$PWD" "$*" >> "$SHIM_LOG"\n' +
      'if [ "$1" = dir ]; then find . \\( -type f -o -type l \\) -print0 > "$SHIM_FIND"; exit "${SHIM_DIR_EXIT:-0}"; fi\n' +
      'exit "${SHIM_GIT_EXIT:-0}"\n',
  );
  // cargo and osv-scanner log `<tool> <argv>` to SHIM_TOOLS_LOG (task 016: the crates/it lock file).
  for (const tool of ['cargo', 'osv-scanner']) {
    writeFileSync(join(dir, tool), `#!/bin/bash\nprintf '%s %s\\n' ${tool} "$*" >> "$SHIM_TOOLS_LOG"\nexit 0\n`);
  }
  writeFileSync(join(dir, 'semgrep'), '#!/bin/bash\nexit 0\n');
  for (const f of readdirSync(dir)) chmodSync(join(dir, f), 0o755);
  writeFileSync(log, '');
  const toolsLog = join(dir, 'tools.log');
  writeFileSync(toolsLog, '');
  const env = scanEnv({ PATH: `${dir}:${process.env.PATH}`, SHIM_LOG: log, SHIM_FIND: found, SHIM_TOOLS_LOG: toolsLog });
  const tools = () => readFileSync(toolsLog, 'utf8').split('\n').filter(Boolean);
  const calls = () =>
    readFileSync(log, 'utf8')
      .split('\n')
      .filter(Boolean)
      .map((l) => {
        const [cwd, argv] = l.split('\t');
        return { cwd, argv };
      });
  const copied = () =>
    readFileSync(found, 'utf8')
      .split('\0')
      .filter(Boolean)
      .map((p) => p.replace(/^\.\//, ''))
      .sort();
  return { env, calls, copied, tools };
}

// The database paths `run` requires before it starts (empty stand-ins; every scanner is a shim).
function fakeDatabases(repo) {
  mkdirSync(join(repo, '.security-db', 'advisory-db', '.git'), { recursive: true });
  mkdirSync(join(repo, '.security-db', 'semgrep'), { recursive: true });
  mkdirSync(join(repo, '.security-db', 'osv'), { recursive: true });
  for (const pack of ['owasp-top-ten', 'rust']) writeFileSync(join(repo, '.security-db', 'semgrep', `${pack}.yml`), '');
}

// T1 — ignored paths (task §8b "must not read") pass; the .claude/worktrees cell is the bug.
for (const rel of ['target/debug/x.rmeta', '.claude/worktrees/x/target/debug/libmuda.rmeta', '.security-db/x.txt']) {
  test(`worktree: a key in ignored ${rel} is not scanned`, { skip: needGitleaks }, () => {
    const repo = tempRepo();
    plant(repo, rel);
    const r = scan(repo);
    assertPasses(r);
    assertCopyRemoved(r.env);
  });
}

// T1b — the copy holds exactly git's list minus entries with no file on disk, both directions.
test("worktree: the copied set equals git's list (tracked + untracked not ignored)", () => {
  const repo = tempRepo();
  plant(repo, 'src/a.txt', { track: true, content: 'a\n' });
  plant(repo, 'notes.txt', { content: 'n\n' });
  plant(repo, 'target/x.rmeta');
  plant(repo, '.security-db/x.txt');
  plant(repo, '.claude/worktrees/x/target/y.rmeta');
  plant(repo, 'local.txt');
  writeFileSync(join(repo, '.git', 'info', 'exclude'), 'local.txt\n');
  plant(repo, 'zz-gone.txt', { track: true, content: 'g\n' });
  rmSync(join(repo, 'zz-gone.txt'));
  plant(repo, '.claude/worktrees/x/k.txt', { track: true, content: 'k\n' });
  const s = shims();
  const r = scan(repo, s.env);
  assert.equal(r.code, 0, r.out);
  const listed = spawnSync('git', ['ls-files', '-z', '--cached', '--others', '--exclude-standard'], {
    cwd: repo,
    encoding: 'utf8',
    env: s.env,
  })
    .stdout.split('\0')
    .filter((p) => p && existsSync(join(repo, p)))
    .sort();
  assert.deepEqual(listed, ['.claude/worktrees/x/k.txt', '.gitignore', '.gitleaks.toml', 'notes.txt', 'src/a.txt']);
  assert.deepEqual(s.copied(), listed);
  const [call] = s.calls();
  assert.equal(call.argv, 'dir --no-banner --redact --verbose --exit-code 1 .');
  assert.ok(call.cwd.startsWith(join(r.env.TMPDIR, 'ocui-gitleaks.')), call.cwd);
  assertCopyRemoved(r.env);
});

// T2–T7, T13, T14 — shapes the scan must still catch: [name, path, tracked].
const CAUGHT = [
  ['T2 tracked', 'src/config.txt', true],
  ['T3 untracked, not ignored', 'notes.txt', false],
  ['T4 tracked, name starts with -', '-C', true],
  ['T4 untracked, name starts with -', '-n', false],
  ['T5 name with a space', 'a b.txt', false],
  ['T6 name with a newline', 'a\nb.txt', false],
  ['T7 tracked under a non-ignored target folder', 'crates/x/target/y.txt', true],
  ['T13 a folder and extension made up in this test', 'zz-made-up-dir/thing.qqq-test-kind', false],
  ['T14 force-added under an ignored folder', '.claude/worktrees/x/k.txt', true],
];
for (const [name, rel, track] of CAUGHT) {
  test(`worktree: a key is caught (${name})`, { skip: needGitleaks }, () => {
    const repo = tempRepo();
    plant(repo, rel, { track });
    const r = scan(repo);
    assertFails(r, rel.includes('\n') ? undefined : rel);
    assertCopyRemoved(r.env);
  });
}

// T8 — symlinks to a file and a directory outside the checkout are not followed.
test('worktree: tracked symlinks out of the checkout are not followed', { skip: needGitleaks }, () => {
  const outside = tempDir('ocui-outside-');
  writeFileSync(join(outside, 'secret.txt'), SECRET);
  const repo = tempRepo();
  symlinkSync(join(outside, 'secret.txt'), join(repo, 'link'));
  symlinkSync(outside, join(repo, 'linkdir'));
  git(repo, ['add', 'link', 'linkdir']);
  assertPasses(scan(repo));
  plant(repo, 'src/real.txt', { track: true });
  assertFails(scan(repo), 'src/real.txt');
});

// T9 — thousands of files: the list goes through pipes, not argv.
test('worktree: 3000 files, the key in the last one, is caught; without it, passes', { skip: needGitleaks }, () => {
  const repo = tempRepo();
  mkdirSync(join(repo, 'f'));
  for (let i = 0; i < 3000; i += 1) writeFileSync(join(repo, 'f', `${i}.txt`), `line ${i}\n`);
  assertPasses(scan(repo));
  writeFileSync(join(repo, 'f', '2999.txt'), SECRET);
  assertFails(scan(repo), 'f/2999.txt');
});

// T10 — nothing to scan passes.
test('worktree: an empty repo passes', { skip: needGitleaks }, () => {
  assertPasses(scan(tempRepo({ config: false })));
});
test('worktree: a repo whose only key is in an ignored file passes', { skip: needGitleaks }, () => {
  const repo = tempRepo({ config: false });
  writeFileSync(join(repo, '.gitignore'), '/target/\n');
  plant(repo, 'target/x');
  assertPasses(scan(repo));
});

// T11 — a tracked file deleted on disk (listed last) does not break the copy.
test('worktree: a deleted tracked file is skipped, the rest is scanned', { skip: needGitleaks }, () => {
  const repo = tempRepo();
  plant(repo, 'src/a.txt', { track: true, content: 'clean\n' });
  plant(repo, 'zz-gone.txt', { track: true });
  rmSync(join(repo, 'zz-gone.txt'));
  assertPasses(scan(repo));
  plant(repo, 'src/a.txt', { track: true });
  assertFails(scan(repo), 'src/a.txt');
});

// T12 — .git/info/exclude is one of git's ignore sources.
test('worktree: a file listed in .git/info/exclude is skipped; not listed, caught', { skip: needGitleaks }, () => {
  const repo = tempRepo();
  plant(repo, 'local.txt');
  assertFails(scan(repo), 'local.txt');
  writeFileSync(join(repo, '.git', 'info', 'exclude'), 'local.txt\n');
  assertPasses(scan(repo));
});

// T19 — known limit: an untracked nested repo is one directory entry; its contents are not copied.
test('worktree: the contents of an untracked nested git repo are not scanned (known limit)', { skip: needGitleaks }, () => {
  const repo = tempRepo();
  mkdirSync(join(repo, 'nested'));
  git(join(repo, 'nested'), ['init', '-q']);
  plant(repo, 'nested/s.txt');
  assertPasses(scan(repo));
});

// T15 — gitleaks dir exits non-zero → the gate names the working-tree scan and fails.
test('run: a failing working-tree scan fails the gate, naming it', () => {
  const repo = tempRepo();
  fakeDatabases(repo);
  const s = shims();
  const r = scan(repo, { ...s.env, SHIM_DIR_EXIT: '1' }, 'run');
  assert.equal(r.code, 1, r.out);
  assert.match(r.stderr, /security: failed: gitleaks \(working tree\)\n$/);
  assert.ok(!r.stderr.includes('gitleaks (commits)'), r.stderr);
});

// T16 — not a git repo: the copy pipeline fails, gitleaks dir never runs, the copy is removed.
test('worktree: outside a git repo the scan fails before gitleaks runs', () => {
  const parent = tempDir('ocui-plain-');
  const plain = join(parent, 'plain');
  mkdirSync(plain);
  writeFileSync(join(plain, 'x.txt'), 'x\n');
  const s = shims();
  const r = scan(plain, { ...s.env, GIT_CEILING_DIRECTORIES: parent });
  assert.notEqual(r.code, 0, r.out);
  assert.deepEqual(s.calls(), []);
  assertCopyRemoved(r.env);
});

// T17 — the gate passes with every scanner green; `gitleaks git` keeps its exact argv and cwd.
test('run: all scanners pass; gitleaks git argv unchanged, gitleaks dir runs in the copy', () => {
  const repo = tempRepo();
  fakeDatabases(repo);
  const s = shims();
  const r = scan(repo, s.env, 'run');
  assert.equal(r.code, 0, r.out);
  assert.match(r.stdout, /security: all scanners passed/);
  const calls = s.calls();
  assert.deepEqual(
    calls.map((c) => c.argv),
    ['git --no-banner --redact --verbose --exit-code 1 .', 'dir --no-banner --redact --verbose --exit-code 1 .'],
  );
  assert.equal(calls[0].cwd, repo);
  assert.ok(calls[1].cwd.startsWith(join(r.env.TMPDIR, 'ocui-gitleaks.')), calls[1].cwd);
  assertCopyRemoved(r.env);
});

// ---------------------------------------------------------------------------------------------
// Task 016: the make it client (crates/it) is its own workspace with its own Cargo.lock; `run`
// scans that lock file too (plan R2), and the fixture password is allowed by gitleaks only at
// tests/it/ocserv/it-user.env (plan G7, R8). Task 030.02: osv-scanner reads the root
// osv-scanner.toml for both lock files (`--config`).

test('run: cargo audit, cargo deny and osv-scanner also scan crates/it/Cargo.lock', () => {
  const repo = tempRepo();
  fakeDatabases(repo);
  const s = shims();
  const r = scan(repo, s.env, 'run');
  assert.equal(r.code, 0, r.out);
  assert.deepEqual(s.tools(), [
    'cargo audit --db .security-db/advisory-db --no-fetch --deny warnings',
    'cargo audit --db .security-db/advisory-db --no-fetch --deny warnings --file crates/it/Cargo.lock',
    'cargo deny --locked --offline check',
    'cargo deny --manifest-path crates/it/Cargo.toml --locked --offline check',
    'osv-scanner scan source --config osv-scanner.toml --lockfile Cargo.lock --lockfile crates/it/Cargo.lock --offline-vulnerabilities',
  ]);
});

const FIXTURE = readFileSync(join(ROOT, 'tests', 'it', 'ocserv', 'it-user.env'), 'utf8');

test('the make it fixture passes only at tests/it/ocserv/it-user.env', { skip: needGitleaks }, () => {
  const repo = tempRepo();
  plant(repo, 'tests/it/ocserv/it-user.env', { content: FIXTURE });
  const ok = scan(repo);
  assert.equal(ok.code, 0, ok.out);
  for (const rel of ['src/it-user.env', 'tests/it/other.env', 'tests/it/ocserv/it-user.env.bak', 'it-user.env']) {
    const other = tempRepo();
    plant(other, 'tests/it/ocserv/it-user.env', { content: FIXTURE });
    plant(other, rel, { content: FIXTURE });
    const r = scan(other);
    assert.equal(r.code, 1, `${rel}: ${r.out}`);
    assert.match(r.out, /RuleID:\s+generic-api-key/, rel);
    assert.ok(r.out.includes('leaks found: 1'), `${rel}: ${r.out}`);
  }
});

// ---------------------------------------------------------------------------------------------
// Task 034.05: the .gitleaks.toml allow-lists for packaging/brew-lock.txt ignore generic-api-key
// findings only (generic-api-key reads the formula `stoken` as a keyword), and only on whole
// `stoken` lock rows. A finding of any other rule on such a row (a key in the version or formula
// column, in the lock or in another file), a generic-api-key finding on another formula's row, a
// secret placed anywhere else in that file, or a lock row whose fields leave the lock's grammar is
// still found, in the working tree scan (`worktree`) and in the commit scan (`gitleaks git`, whose
// line target starts with a newline). The planted tokens are joined at runtime.
const LOCK = readFileSync(join(ROOT, 'packaging', 'brew-lock.txt'), 'utf8');
const GH = KEY; // rule aws-access-token
const STRIPE = 'sk_' + 'live_' + 'q7Rz2VxWbLpMn3K8tYc4HdJf'; // rule stripe-access-token
const STOKEN_ROW = LOCK.split('\n').find((l) => l.startsWith('stoken\t') && l.includes('\tarm64\t'));
const STOKEN_X86 = LOCK.split('\n').find((l) => l.startsWith('stoken\t') && l.includes('\tx86_64\t'));

function lockScan(content, rel = 'packaging/brew-lock.txt') {
  const repo = tempRepo();
  plant(repo, rel, { track: true, content });
  const tree = scan(repo);
  git(repo, ['-c', 'user.email=t@example.invalid', '-c', 'user.name=t', 'commit', '-q', '-m', 'lock']);
  const r = spawnSync('gitleaks', ['git', '--no-banner', '--redact', '--verbose', '--exit-code', '1', '.'], { cwd: repo, env: scanEnv(), encoding: 'utf8' });
  return { tree, commits: { code: r.status, out: `${r.stdout}${r.stderr}` } };
}

test('034.05: the repo lock (a stoken row included) passes both scans', { skip: needGitleaks }, () => {
  assert.ok(STOKEN_ROW, 'the lock has an arm64 stoken row');
  const { tree, commits } = lockScan(LOCK);
  assertPasses(tree);
  assert.equal(commits.code, 0, commits.out);
});

for (const [name, edit] of [
  ['a token on a comment line', (t) => t.replace('# Columns:', `# aws_key = "${GH}"\n# Columns:`)],
  ['a token after a lock row on its own line', (t) => `${t}aws_key = "${GH}"\n`],
  ['a token in the sha256 column of a stoken row', (t) => t.replace(STOKEN_ROW, STOKEN_ROW.replace(/[0-9a-f]{64}$/, GH))],
  ['a token in the source column of a stoken row', (t) => t.replace(STOKEN_ROW, STOKEN_ROW.replace('bottle:arm64_sequoia', GH))],
  ['a stoken row with a sixth field holding a token', (t) => t.replace(STOKEN_ROW, `${STOKEN_ROW}\t${GH}`)],
]) {
  test(`034.05: ${name} in packaging/brew-lock.txt → found by both scans`, { skip: needGitleaks }, () => {
    const { tree, commits } = lockScan(edit(LOCK));
    assert.equal(tree.code, 1, tree.out);
    assert.ok(/leaks found: [1-9]/.test(tree.out), tree.out);
    assert.equal(commits.code, 1, commits.out);
    assert.ok(/leaks found: [1-9]/.test(commits.out), commits.out);
  });
}

// Round 2 (security review F1): the allow-lists are scoped to generic-api-key (`targetRules`) and
// to `stoken` rows. Each row: [name, file, content, the rule expected in both scans]. Every
// content is a whole line of lock-row shape, so only the rule scope or the `stoken` formula column
// decides; the versions keep the lock grammar (parseLock accepts an AKIA… version).
const SHA = 'e'.repeat(64);
for (const [name, rel, content, rule] of [
  ['an AWS key in the version column of the arm64 stoken row', 'packaging/brew-lock.txt', LOCK.replace(STOKEN_ROW, STOKEN_ROW.replace('\t0.93\t', `\t${GH}\t`)), 'aws-access-token'],
  ['an AWS key in the version column of the x86_64 stoken row', 'packaging/brew-lock.txt', LOCK.replace(STOKEN_X86, STOKEN_X86.replace('\t0.93\t', `\t${GH}\t`)), 'aws-access-token'],
  ['an AWS key in the version column of a stoken row, bottle:all, in cfg.toml', 'cfg.toml', `stoken\t${GH}\tarm64\tbottle:all\t${SHA}\n`, 'aws-access-token'],
  ['an AWS key in the version column of a stoken row, bottle:sonoma, in crates/x/src/main.rs', 'crates/x/src/main.rs', `stoken\t${GH}\tx86_64\tbottle:sonoma\t${SHA}\n`, 'aws-access-token'],
  ['an AWS key in the version column of another formula row', 'packaging/brew-lock.txt', `${LOCK}gmp\t${GH}\tarm64\tsource\t${SHA}\n`, 'aws-access-token'],
  ['a Stripe key in the formula column', 'packaging/brew-lock.txt', `${LOCK}${STRIPE}\t0.93\tarm64\tsource\t${SHA}\n`, 'stripe-access-token'],
  ['a Stripe key in the formula column, in cfg.toml', 'cfg.toml', `${STRIPE}\t0.93\tarm64\tbottle:all\t${SHA}\n`, 'stripe-access-token'],
  ['a generic-api-key finding on a row of another formula (apitoken)', 'packaging/brew-lock.txt', `${LOCK}apitoken\t0.93\tarm64\tbottle:arm64_sequoia\t${SHA}\n`, 'generic-api-key'],
  ['a generic-api-key finding on a stoken row whose version starts with a letter', 'packaging/brew-lock.txt', `${LOCK}stoken\tv0.93\tarm64\tbottle:arm64_sequoia\t${SHA}\n`, 'generic-api-key'],
]) {
  test(`034.05 r2: ${name} → ${rule} found by both scans`, { skip: needGitleaks }, () => {
    const { tree, commits } = lockScan(content, rel);
    for (const r of [tree, commits]) {
      assert.equal(r.code, 1, r.out);
      assert.match(r.out, new RegExp(`RuleID:\\s+${rule}\\s`), r.out);
    }
  });
}

const LIMIT_ROW = `stoken\t0.93\tarm64\tbottle:arm64_sequoia\t${'0123456789abcdef'.repeat(4)}`;
// Round 3 (review r2 F1): the round-1 sec F1 sibling table, one test per row, both scans. Each
// row: [name, lock content, the rule expected, or null for "no finding" (the stated limit:
// a generic-api-key-only value in the sha256 column of a whole stoken row is ignored)].
for (const [name, content, rule] of [
  ['an AWS key in the formula column', `${LOCK}${GH}\t0.93\tarm64\tsource\t${SHA}\n`, 'aws-access-token'],
  ['a stoken row followed by a space and an AWS key', LOCK.replace(STOKEN_ROW, `${STOKEN_ROW} ${GH}`), 'aws-access-token'],
  ['a CRLF stoken row', LOCK.replace(STOKEN_ROW, `${STOKEN_ROW}\r`), 'generic-api-key'],
  ['a stoken row with arch arm65', LOCK.replace(STOKEN_ROW, STOKEN_ROW.replace('\tarm64\t', '\tarm65\t')), 'generic-api-key'],
  ['a 64-hex value in the sha256 column of a stoken row (stated limit)', `${LOCK}${LIMIT_ROW}\n`, null],
]) {
  test(`034.05 r3 sibling: ${name} → ${rule ?? 'no finding (stated limit)'} in both scans`, { skip: needGitleaks }, () => {
    const { tree, commits } = lockScan(content);
    for (const r of [tree, commits]) {
      if (rule === null) {
        assert.equal(r.code, 0, r.out);
        assert.ok(r.out.includes('no leaks found'), r.out);
      } else {
        assert.equal(r.code, 1, r.out);
        assert.match(r.out, new RegExp(`RuleID:\\s+${rule}\\s`), r.out);
      }
    }
  });
}

// The limit row is ignored because of the 034.05 lists: without them (the config cut before
// them), generic-api-key reports it.
test('034.05 r3 sibling: the stated-limit row is found by generic-api-key without the 034.05 lists', { skip: needGitleaks }, () => {
  const dir = tempDir('ocui-limit-');
  const toml = readFileSync(join(ROOT, '.gitleaks.toml'), 'utf8');
  const cut = toml.indexOf('# Task 034.05: the `stoken` rows');
  assert.ok(cut > 0);
  writeFileSync(join(dir, 'plain.toml'), toml.slice(0, cut));
  mkdirSync(join(dir, 'scan'));
  writeFileSync(join(dir, 'scan', 'brew-lock.txt'), `${LIMIT_ROW}\n`);
  const r = spawnSync('gitleaks', ['dir', '--no-banner', '--redact', '--verbose', '--exit-code', '1', '-c', join(dir, 'plain.toml'), join(dir, 'scan')], { env: scanEnv(), encoding: 'utf8' });
  assert.equal(r.status, 1, `${r.stdout}${r.stderr}`);
  assert.match(`${r.stdout}${r.stderr}`, /RuleID:\s+generic-api-key\s/);
});

test('034.05: no file is skipped: a key in scripts/tests/release-brew-lock.test.mjs is found', { skip: needGitleaks }, () => {
  const repo = tempRepo();
  plant(repo, 'scripts/tests/release-brew-lock.test.mjs', { track: true });
  assertFails(scan(repo), 'scripts/tests/release-brew-lock.test.mjs');
});

test('034.05: the allow-lists name no path, target generic-api-key only and match whole stoken lines only', () => {
  const toml = readFileSync(join(ROOT, '.gitleaks.toml'), 'utf8');
  const lists = toml.split('[[allowlists]]').slice(1);
  const lock = lists.filter((l) => /^description = "[^"]*\(task 034\.05\)"$/m.test(l));
  assert.equal(lock.length, 2);
  for (const l of lock) {
    assert.ok(!/^paths\s*=/m.test(l), l);
    assert.match(l, /^regexTarget = "line"$/m);
    const targets = l.match(/^targetRules\s*=.*$/gm);
    assert.deepEqual(targets, ['targetRules = ["generic-api-key"]'], l);
    assert.ok(l.includes("regexes = ['''\\A\\n?stoken\\") && l.includes("\\z''']"), l);
  }
});

// Task 034.05 round 2: the commit-scoped list for one plan line of commit 0f8fa17d. Structure: one
// commit, generic-api-key only, condition AND, one anchored line. Behaviour (the repo's list with
// the commit id replaced by the test commit's): that line is ignored in that commit only, and a
// generic-api-key finding on another line of the same commit is still found.
const PLAN_COMMIT = '0f8fa17d92dbc8d5f7ddb20cd19f0e037c96ca2a';
test('034.05 r2: the plan-line list names one commit, generic-api-key only, condition AND, one whole line', () => {
  const toml = readFileSync(join(ROOT, '.gitleaks.toml'), 'utf8');
  const lists = toml.split('[[allowlists]]').slice(1).filter((l) => l.includes('(task 034.05 round 2)"'));
  assert.equal(lists.length, 1);
  const [l] = lists;
  assert.deepEqual(l.match(/^targetRules\s*=.*$/gm), ['targetRules = ["generic-api-key"]']);
  assert.deepEqual(l.match(/^condition\s*=.*$/gm), ['condition = "AND"']);
  assert.deepEqual(l.match(/^commits\s*=.*$/gm), [`commits = ["${PLAN_COMMIT}"]`]);
  assert.ok(!/^paths\s*=/m.test(l), l);
  assert.match(l, /^regexes = \['''\\A\\n\?Probe for the [^\n]*\\z'''\]$/m);
});

test('034.05 r2: the plan-line list ignores that line in its commit only; another generic-api-key line of the commit is found', { skip: needGitleaks }, () => {
  const repo = tempRepo();
  const line = 'Probe for the `stoken`-only formula column: the lock without the 034.05 lists → one finding, generic-api-key, line `stoken\t0.93\tarm64\tbottle:arm64_sequoia\t…` (gitleaks 8.30.1); no other row is flagged.\n';
  plant(repo, 'plan.md', { track: true, content: line });
  plant(repo, 'other.txt', { track: true, content: `apitoken\t0.93\tarm64\tbottle:arm64_sequoia\t${'e'.repeat(64)}\n` });
  git(repo, ['-c', 'user.email=t@example.invalid', '-c', 'user.name=t', 'commit', '-q', '-m', 'plan']);
  const sha = git(repo, ['rev-parse', 'HEAD']).trim();
  const cfg = readFileSync(join(ROOT, '.gitleaks.toml'), 'utf8');
  const leaks = (config) => {
    writeFileSync(join(repo, '.gitleaks.toml'), config);
    const r = spawnSync('gitleaks', ['git', '--no-banner', '--redact', '--verbose', '--exit-code', '1', '.'], { cwd: repo, env: scanEnv(), encoding: 'utf8' });
    return [...`${r.stdout}${r.stderr}`.matchAll(/^File:\s+(\S+)$/gm)].map((m) => m[1]).sort();
  };
  assert.deepEqual(leaks(cfg.replace(PLAN_COMMIT, sha)), ['other.txt']);
  assert.deepEqual(leaks(cfg), ['other.txt', 'plan.md']);
});
