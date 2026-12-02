// Task 034.04 (D5): scripts/release/local-cask.mjs turns the cask the dry run's `dry-cask` job
// rendered (real release URLs) into one that installs the run's own zips (file:// URLs), for
// install-test.sh in `dry-install-test`. Inputs: the two golden casks render-cask.mjs writes.
// Run: node --test 'scripts/tests/*.test.mjs' (scripts/app-test.sh runs it in `make test`).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { dirname, join } from 'node:path';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';

const HERE = dirname(fileURLToPath(import.meta.url));
const SCRIPT = join(HERE, '..', 'release', 'local-cask.mjs');
const URL_LINE = '  url "https://github.com/ofsazib/openconnect-ui/releases/download/v#{version}/OpenConnect-UI-#{version}-#{arch}.zip"';
const ZIPS = ['OpenConnect-UI-1.2.3-arm64.zip', 'OpenConnect-UI-1.2.3-x86_64.zip'];

/** Runs local-cask in a temp dir holding `assets/` (the zips) and the cask; returns the out text. */
function run({ fixture = 'cask-sonoma.rb', cask, zipDir = 'assets', zips = ZIPS, edit, args } = {}) {
  const dir = mkdtempSync(join(tmpdir(), 'ocui-local-cask-'));
  try {
    mkdirSync(join(dir, 'assets'));
    for (const z of zips) writeFileSync(join(dir, 'assets', z), 'zip');
    const text = cask ?? readFileSync(join(HERE, 'fixtures', fixture), 'utf8');
    writeFileSync(join(dir, 'in.rb'), text);
    edit?.(dir);
    const r = spawnSync('node', [SCRIPT, ...(args ?? ['in.rb', zipDir, 'out/openconnect-ui.rb'])], { cwd: dir, encoding: 'utf8' });
    const outFile = join(dir, 'out/openconnect-ui.rb');
    return { code: r.status, out: r.stdout, err: r.stderr, text, result: existsSync(outFile) ? readFileSync(outFile, 'utf8') : null, real: realpathSync(dir) };
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

for (const fixture of ['cask-sonoma.rb', 'cask-sonoma-sequoia.rb']) {
  test(`${fixture}: only the url line changes, to file://<realpath of the zip dir>`, () => {
    const r = run({ fixture });
    assert.equal(r.code, 0, r.err);
    const want = r.text.replace(`${URL_LINE}\n`, `  url "file://${r.real}/assets/OpenConnect-UI-#{version}-#{arch}.zip"\n`);
    assert.notEqual(want, r.text);
    assert.equal(r.result, want);
    assert.equal(r.out, 'local-cask: out/openconnect-ui.rb\n');
    // Every other line (sha256, version, uninstall, zap) is byte-equal.
    const a = r.text.split('\n');
    const b = r.result.split('\n');
    assert.equal(a.length, b.length);
    assert.deepEqual(a.map((l, i) => l === b[i]).filter((same) => !same).length, 1);
  });
}

// [name, options, exit, stderr]
for (const [name, opts, code, err] of [
  ['no url line', { cask: 'cask "x" do\n  version "1.2.3"\nend\n' }, 1, 'local-cask: in.rb must hold the release url line exactly once\n'],
  ['two url lines', { edit: (d) => writeFileSync(join(d, 'in.rb'), readFileSync(join(d, 'in.rb'), 'utf8').replace(URL_LINE, `${URL_LINE}\n${URL_LINE}`)) }, 1, 'local-cask: in.rb must hold the release url line exactly once\n'],
  ['a url line pointing elsewhere', { edit: (d) => writeFileSync(join(d, 'in.rb'), readFileSync(join(d, 'in.rb'), 'utf8').replace('ofsazib/openconnect-ui', 'ocui-test/evil')) }, 1, 'local-cask: in.rb must hold the release url line exactly once\n'],
  ['no version line', { edit: (d) => writeFileSync(join(d, 'in.rb'), readFileSync(join(d, 'in.rb'), 'utf8').replace('  version "1.2.3"\n', '')) }, 1, 'local-cask: in.rb must hold one version "X.Y.Z" line\n'],
  ['a version off X.Y.Z', { edit: (d) => writeFileSync(join(d, 'in.rb'), readFileSync(join(d, 'in.rb'), 'utf8').replace('version "1.2.3"', 'version "1.2"')) }, 1, 'local-cask: in.rb must hold one version "X.Y.Z" line\n'],
  ['a missing x86_64 zip', { zips: [ZIPS[0]] }, 1, 'local-cask: assets has no regular file OpenConnect-UI-1.2.3-x86_64.zip\n'],
  ['a zip that is a directory', { zips: [ZIPS[0]], edit: (d) => mkdirSync(join(d, 'assets', ZIPS[1])) }, 1, 'local-cask: assets has no regular file OpenConnect-UI-1.2.3-x86_64.zip\n'],
  ['a zip that is a symlink', { zips: [ZIPS[0]], edit: (d) => symlinkSync(join(d, 'assets', ZIPS[0]), join(d, 'assets', ZIPS[1])) }, 1, 'local-cask: assets has no regular file OpenConnect-UI-1.2.3-x86_64.zip\n'],
  ['a zip dir with a space', { zipDir: 'my assets', edit: (d) => { mkdirSync(join(d, 'my assets')); for (const z of ZIPS) writeFileSync(join(d, 'my assets', z), 'z'); } }, 1, 'is not a plain absolute path'],
  ['a zip dir with #', { zipDir: 'a#{x}', edit: (d) => { mkdirSync(join(d, 'a#{x}')); for (const z of ZIPS) writeFileSync(join(d, 'a#{x}', z), 'z'); } }, 1, 'is not a plain absolute path'],
  ['a zip dir with a quote', { zipDir: 'a"b', edit: (d) => { mkdirSync(join(d, 'a"b')); for (const z of ZIPS) writeFileSync(join(d, 'a"b', z), 'z'); } }, 1, 'is not a plain absolute path'],
  ['a missing zip dir', { zipDir: 'nope' }, 1, 'local-cask: nope is not a directory\n'],
  ['a missing cask', { args: ['missing.rb', 'assets', 'out/openconnect-ui.rb'] }, 1, 'local-cask: cannot read missing.rb\n'],
  ['two arguments', { args: ['in.rb', 'assets'] }, 2, 'usage: node scripts/release/local-cask.mjs <cask> <zip dir> <out>\n'],
  ['four arguments', { args: ['in.rb', 'assets', 'o.rb', 'x'] }, 2, 'usage: node scripts/release/local-cask.mjs <cask> <zip dir> <out>\n'],
]) {
  test(`refused: ${name} → exit ${code}, nothing written`, () => {
    const r = run(opts);
    assert.equal(r.code, code, r.err);
    assert.ok(r.err.includes(err), r.err);
    assert.equal(r.result, null);
  });
}
