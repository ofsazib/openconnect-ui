// The formula list of the release build's Homebrew steps (task 034.04, Guard 4 closure ruling),
// shared by brew-current.mjs (upgrade, stable check, snapshot) and brew-cache.mjs key (the cache
// key). Zero dependencies; Node >= 20.
//
// closure(formula, brew, fail) is the union of three sources, in this order, each name kept at its
// first occurrence and none dropped:
//   1. `brew deps --formula <formula>`              (the declared dependency closure)
//   2. `brew deps --formula --installed <formula>`  (what the installed kegs record)
//   3. walkFormulae(fail)                           (the formula of every file the bundle walk reaches)
// preceded by <formula> itself. Every name of every source must match FORMULA_NAME, else
// fail(`dependency name '<n>' is not a formula name`).
// walkFormulae runs `/bin/bash <repo>/packaging/bundle-openconnect.sh --formulae` (the path is this
// module's own location, the argv an array, no shell): the bundle's own walk, which refuses (exit 1)
// any loaded dylib that is neither a system path (lib.sh system_path) nor resolves into
// <brew>/Cellar/<formula>/<version>/, so a dylib whose formula cannot be determined fails the
// closure: any exit other than 0 → fail('the bundle walk failed').
import { spawnSync } from 'node:child_process';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

export const FORMULA_NAME = /^[a-z0-9][a-z0-9@+._-]*$/;

const WALK = join(dirname(fileURLToPath(import.meta.url)), '..', '..', 'packaging', 'bundle-openconnect.sh');

/** The non-empty lines of `text`, each checked against FORMULA_NAME. */
function names(text, fail) {
  const out = text.split('\n').filter((l) => l !== '');
  for (const n of out) if (!FORMULA_NAME.test(n)) fail(`dependency name '${n}' is not a formula name`);
  return out;
}

/** The formulae the bundle walk reaches (empty when no Homebrew openconnect is installed). */
export function walkFormulae(fail) {
  const r = spawnSync('/bin/bash', [WALK, '--formulae'], {
    encoding: 'utf8',
    maxBuffer: 16 * 1024 * 1024,
    stdio: ['ignore', 'pipe', 'inherit'],
  });
  if (r.status !== 0) fail('the bundle walk failed');
  return names(r.stdout, fail);
}

/** `[formula, ...]` plus each name of `lists` not yet in it, in order. */
export function union(formula, lists) {
  const out = [formula];
  for (const l of lists) for (const n of l) if (!out.includes(n)) out.push(n);
  return out;
}

/** The three sources above; `brew(argv)` returns a brew call's stdout (or exits). */
export function closure(formula, brew, fail) {
  const declared = names(brew(['deps', '--formula', formula]), fail);
  const installed = names(brew(['deps', '--formula', '--installed', formula]), fail);
  const walked = walkFormulae(fail);
  return { names: union(formula, [declared, installed, walked]), walked };
}
