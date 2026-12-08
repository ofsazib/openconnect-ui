#!/usr/bin/env node
// The rendered cask's root actions, whole-cask (task 048 G1; plan review F1, F4). The release
// workflow's `cask` and `dry-cask` jobs run it on the output of
// `brew info --cask --json=v2 --variations <cask>` for the cask they rendered, in their scratch
// tap, so Homebrew's own loader parses the cask (no pattern over the Ruby text). Zero
// dependencies; Node >= 20.
//
// usage: node scripts/release/cask-sudo-check.mjs <info.json> --bundle-id <id>
// The document must be {casks: [one cask], formulae: [] or absent}. The cask must hold no
// `language_variations` and a `variations` object (present only with --variations) whose every
// value is an object without `language_variations`. Each artifact list, `casks[0].artifacts` and
// every `variations.<tag>.artifacts`, must hold exactly one each of these four, nothing else:
//   app               {app: ["OpenConnect UI.app"], target: <absolute path ending
//                     /OpenConnect UI.app, no . or .. segment>}
//   postflight_steps  equal to POSTFLIGHT (the template block's JSON: the quarantine removal, the
//                     bundle's install.sh under sudo with no argument, the two result lines)
//   uninstall         equal to [{launchctl: "<id>.helper", quit: "<id>",
//                     script: {executable: "<app target>/Contents/Resources/helper/uninstall.sh",
//                     sudo: true}}]
//   zap               one entry with keys from {script, trash}: script's keys from
//                     {executable, args} (so no sudo), executable a string, args strings; trash a
//                     list of strings each starting ~/ with no . or .. segment
// Prints `cask-sudo-check: ok`. Exit: 0 ok; 1 a refused shape (named on stderr); 2 usage or an
// unreadable file.
import { readFileSync } from 'node:fs';
import { basename } from 'node:path';
import { isDeepStrictEqual } from 'node:util';

const APP_NAME = 'OpenConnect UI.app';
const KINDS = ['app', 'postflight_steps', 'uninstall', 'zap'];
const INSTALL_SH = '{{appdir}}/OpenConnect UI.app/Contents/Resources/helper/install.sh';
const MARKER = '{{temp}}/ocui-helper-installed';
const POSTFLIGHT = [
  {
    steps: [
      { command: { path: '/usr/bin/xattr' }, type: 'run', args: ['-dr', 'com.apple.quarantine', '{{appdir}}/OpenConnect UI.app'] },
      {
        command: { path: INSTALL_SH },
        sudo: true,
        allow_failure: true,
        stdout_path: { path: MARKER },
        guards: [{ path: INSTALL_SH, condition: 'if_exists', id: '1' }],
        type: 'run',
      },
      {
        command: { path: '/bin/echo' },
        print_stdout: true,
        guards: [{ path: MARKER, condition: 'if_exists', id: '2' }],
        type: 'run',
        args: ['OpenConnect UI: Helper installed.'],
      },
      {
        command: { path: '/bin/echo' },
        print_stdout: true,
        guards: [{ path: MARKER, condition: 'unless_exists', id: '3' }],
        type: 'run',
        args: ['OpenConnect UI: Helper not installed; the app will ask for your administrator password at next launch.'],
      },
    ],
  },
];

function die(code, why) {
  process.stderr.write(`${why}\n`);
  process.exit(code);
}

const refuse = (why) => die(1, `cask-sudo-check: ${why}`);
const isObject = (v) => v !== null && typeof v === 'object' && !Array.isArray(v);
const isStrings = (v) => Array.isArray(v) && v.every((s) => typeof s === 'string');
const keysOnly = (o, allowed) => Object.keys(o).every((k) => allowed.includes(k));
const plainSegments = (p) => p.split('/').every((s) => s !== '.' && s !== '..');

const USAGE = 'usage: cask-sudo-check.mjs <info.json> --bundle-id <id>';
const args = process.argv.slice(2);
if (args.length !== 3 || args[1] !== '--bundle-id') die(2, USAGE);
const [file, , id] = args;
if (!/^[a-z0-9]+(\.[a-z0-9-]+)+$/.test(id)) die(2, `cask-sudo-check: --bundle-id '${id}' is not a bundle id`);

let text;
try {
  text = readFileSync(file, 'utf8');
} catch {
  die(2, `cask-sudo-check: cannot read ${file}`);
}
let doc;
try {
  doc = JSON.parse(text);
} catch {
  refuse(`${basename(file)} is not JSON`);
}

if (!isObject(doc)) refuse('the document is not an object');
if (!Array.isArray(doc.casks) || doc.casks.length !== 1) refuse('casks is not one cask');
if (doc.formulae !== undefined && !(Array.isArray(doc.formulae) && doc.formulae.length === 0)) refuse('formulae is not empty');
const cask = doc.casks[0];
if (!isObject(cask)) refuse('casks[0] is not an object');
if (Object.hasOwn(cask, 'language_variations')) refuse('casks[0]: language_variations is not allowed');
checkArtifacts('casks[0].artifacts', cask.artifacts);
if (!isObject(cask.variations)) refuse('casks[0].variations is not an object (run brew info with --variations)');
for (const [tag, variation] of Object.entries(cask.variations)) {
  const where = `casks[0].variations.${tag}`;
  if (!isObject(variation)) refuse(`${where} is not an object`);
  if (Object.hasOwn(variation, 'language_variations')) refuse(`${where}: language_variations is not allowed`);
  if (Object.hasOwn(variation, 'artifacts')) checkArtifacts(`${where}.artifacts`, variation.artifacts);
}
process.stdout.write('cask-sudo-check: ok\n');

/** Holds one artifact list to the four pinned artifacts; refuses (exits) on anything else. */
function checkArtifacts(where, list) {
  if (!Array.isArray(list)) refuse(`${where} is not an array`);
  const found = {};
  list.forEach((entry, i) => {
    if (!isObject(entry)) refuse(`${where}[${i}] is not an object`);
    const keys = Object.keys(entry);
    const kind = keys.includes('app') ? 'app' : keys.length === 1 ? keys[0] : null;
    if (kind === null) refuse(`${where}[${i}] is not one artifact (keys ${keys.join(', ')})`);
    if (!KINDS.includes(kind)) refuse(`${where}: artifact ${kind} is not allowed (allowed: ${KINDS.join(', ')})`);
    if (Object.hasOwn(found, kind)) refuse(`${where}: artifact ${kind} appears more than once`);
    found[kind] = entry;
  });
  for (const kind of KINDS) if (!Object.hasOwn(found, kind)) refuse(`${where}: no ${kind} artifact`);

  const app = found.app;
  if (!keysOnly(app, ['app', 'target'])) refuse(`${where}: app has keys ${Object.keys(app).join(', ')}; allowed: app, target`);
  if (!isDeepStrictEqual(app.app, [APP_NAME])) refuse(`${where}: app is not ["${APP_NAME}"]`);
  const target = app.target;
  if (typeof target !== 'string' || !target.startsWith('/') || !target.endsWith(`/${APP_NAME}`) || !plainSegments(target) || /[\0-\x1f]/.test(target)) {
    refuse(`${where}: app target ${JSON.stringify(target)} is not an absolute path ending /${APP_NAME}`);
  }

  if (!isDeepStrictEqual(found.postflight_steps.postflight_steps, POSTFLIGHT)) {
    refuse(`${where}: postflight_steps is not the pinned block (xattr, install.sh under sudo with no argument, the two result lines)`);
  }

  const uninstall = [{ launchctl: `${id}.helper`, quit: id, script: { executable: `${target}/Contents/Resources/helper/uninstall.sh`, sudo: true } }];
  if (!isDeepStrictEqual(found.uninstall.uninstall, uninstall)) refuse(`${where}: uninstall is not the pinned ${JSON.stringify(uninstall)}`);

  const zaps = found.zap.zap;
  if (!Array.isArray(zaps) || zaps.length !== 1 || !isObject(zaps[0])) refuse(`${where}: zap is not one entry`);
  const zap = zaps[0];
  if (!keysOnly(zap, ['script', 'trash'])) refuse(`${where}: zap has keys ${Object.keys(zap).join(', ')}; allowed: script, trash`);
  if (Object.hasOwn(zap, 'script')) {
    const s = zap.script;
    if (!isObject(s) || !keysOnly(s, ['executable', 'args'])) refuse(`${where}: zap script has keys ${isObject(s) ? Object.keys(s).join(', ') : typeof s}; allowed: executable, args`);
    if (typeof s.executable !== 'string') refuse(`${where}: zap script executable is not a string`);
    if (Object.hasOwn(s, 'args') && !isStrings(s.args)) refuse(`${where}: zap script args are not strings`);
  }
  if (Object.hasOwn(zap, 'trash')) {
    const t = zap.trash;
    if (!isStrings(t)) refuse(`${where}: zap trash is not a list of strings`);
    for (const p of t) if (!p.startsWith('~/') || !plainSegments(p.slice(2))) refuse(`${where}: zap trash ${JSON.stringify(p)} is not a path under ~/`);
  }
}
