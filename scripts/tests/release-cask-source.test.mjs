// Task 048 G1 (review r1 F5): scripts/release/cask-source-check.rb holds the rendered cask's Ruby
// source to a closed list of calls, through Ruby's own parser (Prism, `brew ruby`). Green: the two
// golden casks (equal to the template's renders, release-cask.test.mjs), a fresh render of the
// real template, the golden with a local-cask.mjs file:// url. Each refused row is one Ruby construct defined
// here, put into the golden cask-sonoma.rb; the reviewer's R1–R3 shapes come first. All files of
// a table go to one `brew ruby` run (one Ruby start), whose stderr names each refused file.
// Needs Homebrew (`brew` on PATH), a host tool of `make check`.
// Run: node --test 'scripts/tests/*.test.mjs' (scripts/app-test.sh runs it in `make test`).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { dirname, join } from 'node:path';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';

const HERE = dirname(fileURLToPath(import.meta.url));
const ROOT = join(HERE, '..', '..');
const CHECK = join(ROOT, 'scripts/release/cask-source-check.rb');
const RENDER = join(ROOT, 'scripts/release/render-cask.mjs');
const TEMPLATE = join(ROOT, 'packaging/homebrew/openconnect-ui.rb.in');
const GOLDEN = readFileSync(join(HERE, 'fixtures', 'cask-sonoma.rb'), 'utf8');
const GOLDEN2 = readFileSync(join(HERE, 'fixtures', 'cask-sonoma-sequoia.rb'), 'utf8');
const APP_LINE = '  app "OpenConnect UI.app"\n';
const URL_LINE = '  url "https://github.com/ofsazib/openconnect-ui/releases/download/v#{version}/OpenConnect-UI-#{version}-#{arch}.zip"\n';

/** Runs the check on `files` ({name: text}) in one temp dir; returns exit, stdout, stderr lines by file name. */
function check(files, extraArgs = []) {
  const dir = mkdtempSync(join(tmpdir(), 'ocui-cask-source-'));
  try {
    const paths = Object.entries(files).map(([name, text]) => {
      const p = join(dir, name);
      writeFileSync(p, text);
      return p;
    });
    const r = spawnSync('brew', ['ruby', CHECK, ...paths, ...extraArgs], {
      encoding: 'utf8',
      env: { ...process.env, HOMEBREW_NO_AUTO_UPDATE: '1', HOMEBREW_NO_ANALYTICS: '1' },
    });
    assert.notEqual(r.error?.code, 'ENOENT', 'brew is not on PATH (Homebrew is a host tool of make check)');
    const byFile = {};
    for (const line of r.stderr.split('\n')) {
      const m = /^cask-source-check: (.*?\.rb): (.*)$/.exec(line);
      if (m) byFile[m[1].slice(dir.length + 1)] = m[2];
    }
    return { code: r.status, out: r.stdout, err: r.stderr, byFile };
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

const MARKER = '{{temp}}/ocui-helper-installed';
const NOT_MARKER = `remove: the path is not ${JSON.stringify(MARKER)}`;
/** The golden cask with `line` inserted as the first step of postflight_steps (task 048.01). */
const inSteps = (line) => replaced('  postflight_steps do\n', `  postflight_steps do\n${line}\n`);
/** The golden cask with `lines` inserted after the app line. */
const withLines = (lines) => GOLDEN.replace(APP_LINE, `${APP_LINE}\n${lines}\n`);
/** The golden cask with `from` replaced by `to` (from must be in it). */
function replaced(from, to) {
  assert.ok(GOLDEN.includes(from), `fixture holds ${from}`);
  return GOLDEN.replace(from, to);
}

function renderTemplate() {
  const dir = mkdtempSync(join(tmpdir(), 'ocui-cask-render-'));
  try {
    const out = join(dir, 'openconnect-ui.rb');
    const r = spawnSync('node', [RENDER, '--version', '9.8.7', '--sha-arm64', 'c'.repeat(64), '--sha-x86_64', 'd'.repeat(64), '--min-arm64', '13.0', '--min-x86_64', '26.0', '--bundle-id', 'dev.ofsazib.openconnect-ui', '--template', TEMPLATE, '--out', out], { encoding: 'utf8' });
    assert.equal(r.status, 0, r.stderr);
    return readFileSync(out, 'utf8');
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

test('the golden casks, a fresh render of the template and a local file:// url pass', () => {
  const r = check({
    'golden.rb': GOLDEN,
    'golden2.rb': GOLDEN2,
    'render.rb': renderTemplate(),
    'local.rb': GOLDEN.replace(URL_LINE, '  url "file:///Users/runner/work/zips/OpenConnect-UI-#{version}-#{arch}.zip"\n'),
    'comment.rb': withLines('  # system("/usr/bin/true") in a comment does not run'),
  });
  assert.equal(r.code, 0, r.err);
  assert.equal(r.out, 'cask-source-check: ok\n');
  assert.deepEqual(r.byFile, {});
});

// [name, cask text, stderr part]: each → named on stderr, the run exits 1.
const REFUSED = [
  // Review r1 F5, R1–R3: shapes Homebrew's JSON form does not carry.
  ['R1 caveats block with a sudo system_command', withLines('  caveats do\n    system_command "/bin/echo", sudo: true, must_succeed: false\n  end'), 'cask: caveats is not allowed'],
  ['R2 Kernel.system in the cask body', withLines('  Kernel.system("/usr/bin/touch", "/tmp/ocui-test")'), 'has a receiver'],
  ['R2 code before the cask', `system("/usr/bin/true")\n${GOLDEN}`, 'the file holds 2 statements'],
  ['R2 code after the cask', `${GOLDEN}\nsystem("/usr/bin/true")\n`, 'the file holds 2 statements'],
  ['R3 depends_on cask', withLines('  depends_on cask: "ocuirev/probe/other-tool"'), 'depends_on: key cask: is not one of macos'],
  ['depends_on formula', withLines('  depends_on formula: "x"'), 'depends_on: key formula: is not one of macos'],
  ['depends_on macos and arch', replaced('depends_on macos: :sonoma', 'depends_on macos: :sonoma, arch: :arm64'), 'key arch: is not one of macos'],
  ['on_arm depends_on cask', withLines('  on_arm do\n    depends_on cask: "x"\n  end'), 'depends_on: key cask: is not one of macos'],
  // Other stanzas (default refuses: not on the cask list).
  ['preflight_steps', withLines('  preflight_steps do\n    run "/x", sudo: true\n  end'), 'cask: preflight_steps is not allowed'],
  ['legacy postflight block', withLines('  postflight do\n    system_command "/x", sudo: true\n  end'), 'cask: postflight is not allowed'],
  ['legacy uninstall_preflight block', withLines('  uninstall_preflight do\n  end'), 'cask: uninstall_preflight is not allowed'],
  ['installer', withLines('  installer manual: "x.app"'), 'cask: installer is not allowed'],
  ['pkg', withLines('  pkg "x.pkg"'), 'cask: pkg is not allowed'],
  ['binary', withLines('  binary "x"'), 'cask: binary is not allowed'],
  ['on_sonoma :or_older with pkg', withLines('  on_sonoma :or_older do\n    pkg "x.pkg"\n  end'), 'cask: on_sonoma is not allowed'],
  ['on_intel with a postflight block', withLines('  on_intel do\n    postflight do\n      system_command "/x", sudo: true\n    end\n  end'), 'on_arch: postflight is not allowed'],
  ['on_intel with caveats', withLines('  on_intel do\n    caveats "x"\n  end'), 'on_arch: caveats is not allowed'],
  ['a test-defined unknown call', withLines('  ocui_test_call "x"'), 'cask: ocui_test_call is not allowed'],
  // Ruby that is not a DSL call.
  ['bare system', withLines('  system "/usr/bin/true"'), 'cask: system is not allowed'],
  ['backticks', withLines('  `/usr/bin/true`'), 'x_string_node is not a call'],
  ['Kernel::system', withLines('  Kernel::system("/usr/bin/true")'), 'has a receiver'],
  ['self.system', withLines('  self.system("/usr/bin/true")'), 'has a receiver'],
  ['send(:system)', withLines('  send(:system, "/usr/bin/true")'), 'cask: send is not allowed'],
  ['instance_eval', withLines('  instance_eval "system(1)"'), 'cask: instance_eval is not allowed'],
  ['an assignment', withLines('  x = 1'), 'local_variable_write_node is not a call'],
  ['a constant', withLines('  Foo = 1'), 'constant_write_node is not a call'],
  ['a method definition', withLines('  def x; end'), 'def_node is not a call'],
  ['an if', withLines('  if true\n    pkg "x.pkg"\n  end'), 'if_node is not a call'],
  ['BEGIN at the top', `BEGIN { system("/usr/bin/true") }\n${GOLDEN}`, 'the file holds 2 statements'],
  // Arguments (literal only; interpolation only of version, arch, appdir).
  ['interpolated backticks', replaced('version "1.2.3"', 'version "#{`id`}"'), 'an interpolation other than'],
  ['interpolated system', replaced('version "1.2.3"', 'version "#{system("id")}"'), 'an interpolation other than'],
  ['interpolated ENV', replaced('desc "Menu-bar app for OpenConnect VPN connections"', 'desc "#{ENV["X"]}"'), 'an interpolation other than'],
  ['a call as an argument', replaced('homepage "https://github.com/ofsazib/openconnect-ui"', 'homepage File.read("/etc/hosts")'), 'call_node is not a string literal'],
  ['ENV as an argument', replaced('name "OpenConnect UI"', 'name ENV["X"]'), 'call_node is not a string literal'],
  ['a symbol for a string', replaced('version "1.2.3"', 'version :latest'), 'symbol_node is not a string literal'],
  ['an interpolated symbol', replaced('url :url', 'url :"#{system(1)}"'), 'is not a symbol'],
  ['sha256 :no_check', replaced(/sha256 arm:[^\n]*\n[^\n]*\n/.exec(GOLDEN)[0], '  sha256 :no_check\n'), 'sha256: 1 positional arguments; allowed 0'],
  ['url using:', replaced(URL_LINE, `${URL_LINE.trimEnd()}, using: :post\n`), 'url: key using: takes no keys'],
  ['url verified:', replaced(URL_LINE, `${URL_LINE.trimEnd()}, verified: "github.com"\n`), 'url: key verified: takes no keys'],
  ['app target:', replaced(APP_LINE, '  app "OpenConnect UI.app", target: "/tmp/x.app"\n'), 'app: key target: takes no keys'],
  ['a splat argument', replaced(APP_LINE, '  app(*["x"])\n'), 'splat_node is not a string literal'],
  ['a string key', withLines('  depends_on "macos" => :sonoma'), 'key "macos" is not one of macos'],
  ['a double splat', withLines('  depends_on **{ macos: :sonoma }'), 'assoc_splat_node is not a key: value pair'],
  // Blocks (only livecheck, on_arm, on_intel, postflight_steps, if_/unless_path_exists).
  ['livecheck strategy with a block', replaced('    strategy :github_latest\n', '    strategy :github_latest do |x|\n      system("x")\n    end\n'), 'strategy: a block is not allowed'],
  ['livecheck regex', replaced('    strategy :github_latest\n', '    regex(/x/)\n'), 'livecheck: regex is not allowed'],
  ['a block on app', replaced(APP_LINE, '  app "OpenConnect UI.app" do\n  end\n'), 'app: a block is not allowed'],
  ['a block argument', replaced(APP_LINE, '  app "OpenConnect UI.app", &:x\n'), 'app: a block is not allowed'],
  ['block parameters', replaced('  livecheck do\n', '  livecheck do |x|\n'), 'livecheck: block parameters are not allowed'],
  ['livecheck with a system call', replaced('  livecheck do\n', '  livecheck do\n    system("x")\n'), 'livecheck: system is not allowed'],
  // Root-capable stanzas: keys closed (their values are pinned by cask-sudo-check.mjs).
  ['uninstall delete', replaced('            quit:      "dev.ofsazib.openconnect-ui",\n', '            quit:      "dev.ofsazib.openconnect-ui",\n            delete:    "/Library/X",\n'), 'uninstall: key delete: is not one of'],
  ['uninstall early_script', replaced('            quit:      "dev.ofsazib.openconnect-ui",\n', '            quit:      "dev.ofsazib.openconnect-ui",\n            early_script: { executable: "/x", sudo: true },\n'), 'uninstall: key early_script: is not one of'],
  ['uninstall script must_succeed', replaced('              sudo:       true,\n', '              sudo:       true,\n              must_succeed: false,\n'), 'a hash: key must_succeed: is not one of'],
  ['zap pkgutil', withLines('  zap pkgutil: "x"'), 'zap: key pkgutil: is not one of'],
  ['zap script args interpolating ENV', replaced('          "-c",\n', '          "-c#{ENV["X"]}",\n'), 'an interpolation other than'],
  ['run env:', replaced('          must_succeed: false,\n', '          must_succeed: false,\n          env:          { "X" => "1" },\n'), 'run: key env: is not one of'],
  ['run with a block', replaced('print_stdout: true\n    end\n    unless', 'print_stdout: true do\n      end\n    end\n    unless'), 'run: a block is not allowed'],
  ['a nested guard', replaced('    if_path_exists "{{temp}}/ocui-helper-installed" do\n', '    if_path_exists "{{temp}}/ocui-helper-installed" do\n      if_path_exists "/x" do\n      end\n'), 'guarded: if_path_exists is not allowed'],
  ['system_command in postflight_steps', replaced('  postflight_steps do\n', '  postflight_steps do\n    system_command "/x", sudo: true\n'), 'steps: system_command is not allowed'],
  // Task 048.01 (§8b): `remove` takes exactly the literal marker path, no keyword, splat or block.
  ['remove with sudo: true', inSteps(`    remove "${MARKER}", sudo: true`), 'remove: key sudo: takes no keys'],
  ['remove with sudo: :if_needed', inSteps(`    remove "${MARKER}", sudo: :if_needed`), 'remove: key sudo: takes no keys'],
  ['remove with recursive: true', inSteps(`    remove "${MARKER}", recursive: true`), 'remove: key recursive: takes no keys'],
  ['remove with base: :temp', inSteps(`    remove "${MARKER}", base: :temp`), 'remove: key base: takes no keys'],
  ['remove with symlink_target_contains:', inSteps(`    remove "${MARKER}", symlink_target_contains: "x"`), 'remove: key symlink_target_contains: takes no keys'],
  ['remove another {{temp}} path', inSteps('    remove "{{temp}}/other"'), NOT_MARKER],
  ['remove the marker by its /private/tmp path', inSteps('    remove "/private/tmp/ocui-helper-installed"'), NOT_MARKER],
  ['remove the app', inSteps('    remove "{{appdir}}/OpenConnect UI.app"'), NOT_MARKER],
  ['remove a glob', inSteps('    remove "{{temp}}/*"'), NOT_MARKER],
  ['remove the marker with a glob suffix', inSteps(`    remove "${MARKER}*"`), NOT_MARKER],
  ['remove a .. path', inSteps('    remove "{{temp}}/../ocui-helper-installed"'), NOT_MARKER],
  ['remove an ENV-interpolated path', inSteps('    remove "#{ENV["TMPDIR"]}/ocui-helper-installed"'), NOT_MARKER],
  ['remove ENV[...]', inSteps('    remove ENV["X"]'), NOT_MARKER],
  ['remove an array of paths', inSteps(`    remove ["${MARKER}", "/etc/hosts"]`), NOT_MARKER],
  ['remove a symbol', inSteps('    remove :marker'), NOT_MARKER],
  ['remove with no argument', inSteps('    remove'), 'remove: 0 positional arguments; allowed 1'],
  ['remove with two arguments', inSteps(`    remove "${MARKER}", "/etc/hosts"`), 'remove: 2 positional arguments; allowed 1'],
  ['remove with a double splat', inSteps(`    remove "${MARKER}", **{ sudo: true }`), 'remove: assoc_splat_node is not a key: value pair'],
  ['remove with a splat', inSteps(`    remove *["${MARKER}"]`), NOT_MARKER],
  ['remove with a block argument', inSteps(`    remove "${MARKER}", &blk`), 'remove: a block is not allowed'],
  ['remove with a block', inSteps(`    remove "${MARKER}" do\n    end`), 'remove: a block is not allowed'],
  ['remove inside a guard', replaced('    if_path_exists "{{temp}}/ocui-helper-installed" do\n', `    if_path_exists "{{temp}}/ocui-helper-installed" do\n      remove "${MARKER}"\n`), 'guarded: remove is not allowed'],
  ['remove at the cask level', withLines(`  remove "${MARKER}"`), 'cask: remove is not allowed'],
  ['a test-defined step call', inSteps(`    ocui_test_remove "${MARKER}"`), 'steps: ocui_test_remove is not allowed'],
  // The file and the cask call.
  ['another token', replaced('cask "openconnect-ui" do', 'cask "other" do'), 'the statement is not cask "openconnect-ui" do ... end'],
  ['cask block parameters', replaced('cask "openconnect-ui" do', 'cask "openconnect-ui" do |c|'), 'the statement is not cask'],
  ['two casks', `${GOLDEN}\n${GOLDEN}`, 'the file holds 2 statements'],
  ['an empty file', '', 'the file holds 0 statements'],
  ['a parse error', 'cask "openconnect-ui" do\n', 'Ruby parse error'],
];

test('each refused construct is named and the run exits 1', () => {
  const files = Object.fromEntries(REFUSED.map(([, text], i) => [`r${i}.rb`, text]));
  const r = check(files);
  assert.equal(r.code, 1, r.err);
  assert.equal(r.out, '');
  REFUSED.forEach(([name, , part], i) => {
    const why = r.byFile[`r${i}.rb`];
    assert.ok(why !== undefined, `${name}: not refused (stderr: ${r.err})`);
    assert.ok(why.includes(part), `${name}: ${why}`);
  });
});

test('a refused file among passing ones: exit 1, only it named, no ok line', () => {
  const r = check({ 'good.rb': GOLDEN, 'bad.rb': withLines('  ocui_test_call "x"') });
  assert.equal(r.code, 1);
  assert.equal(r.out, '');
  assert.deepEqual(Object.keys(r.byFile), ['bad.rb']);
  assert.match(r.byFile['bad.rb'], /^\d+: cask: ocui_test_call is not allowed/);
});

test('usage: no file → exit 2', () => {
  const r = spawnSync('brew', ['ruby', CHECK], { encoding: 'utf8', env: { ...process.env, HOMEBREW_NO_AUTO_UPDATE: '1' } });
  assert.equal(r.status, 2);
  assert.ok(r.stderr.includes('usage: brew ruby scripts/release/cask-source-check.rb <cask.rb>...'), r.stderr);
});

test('an unreadable file → exit 2, nothing checked', () => {
  const r = spawnSync('brew', ['ruby', CHECK, join(tmpdir(), 'ocui-no-such-cask.rb')], { encoding: 'utf8', env: { ...process.env, HOMEBREW_NO_AUTO_UPDATE: '1' } });
  assert.equal(r.status, 2);
  assert.ok(r.stderr.includes('cask-source-check: cannot read'), r.stderr);
  assert.equal(r.stdout, '');
});
