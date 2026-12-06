// The bundled Homebrew formula lock (task 034.05, ADR 0018): the one reader and writer of
// packaging/brew-lock.txt, shared by scripts/release/brew-lock.mjs (--update, --drift),
// scripts/release/brew-install.mjs (tap, install: Guard 4) and scripts/release/brew-cache.mjs (key).
// Zero dependencies; Node >= 20.
//
// The lock (parseLock, closed grammar; anything else throws `line <n>: <reason>`):
//   - at most 65 536 bytes of ASCII 0x20-0x7e, TAB and LF (no CR, no NUL), ending with LF;
//   - zero or more comment lines (`#` alone or `# ` + text), then exactly one `core<TAB><40 hex>`
//     (the homebrew-core commit), then one or more rows; nothing else after `core`;
//   - a row is 5 TAB-separated fields: formula (FORMULA_NAME, at most 64 chars), version
//     (LOCK_VERSION, at most 64 chars, no `..`; the set has no `_`, so no `_<revision>`), arch
//     (arm64 | x86_64), source (`source`, `bottle:all`, or `bottle:<tag>` with <tag> `arm64_<m>` for
//     arm64 and `<m>` for x86_64, <m> a key of MACOS), sha256 (64 lowercase hex);
//   - rows strictly sorted by (formula, arch) (so no duplicate), one version per formula, an
//     `openconnect` row for each arch, at most 506 rows.
// readLock() reads <repo>/packaging/brew-lock.txt, <repo> fixed from this file's own location (no
// flag, no environment variable); the path must be a regular file (lstat: a symlink, a directory
// or a missing file is refused).
import { createHash } from 'node:crypto';
import { lstatSync, readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { FORMULA_NAME } from '../release/brew-closure.mjs';

export { FORMULA_NAME };

/** The lock's version grammar (no `_`: a Homebrew revision suffix cannot appear). */
export const LOCK_VERSION = /^[0-9A-Za-z][0-9A-Za-z.+-]*$/;
/** macOS bottle tag names and their major versions (closed list). */
export const MACOS = { tahoe: 26, sequoia: 15, sonoma: 14, ventura: 13, monterey: 12, big_sur: 11 };
/** Per release arch: the bottle tag Homebrew asks for on the build runner, its macOS, the runner. */
export const TARGETS = {
  arm64: { tag: 'arm64_sequoia', macos: 15, runner: 'macos-15' },
  x86_64: { tag: 'sequoia', macos: 15, runner: 'macos-15-intel' },
};
export const ARCHS = ['arm64', 'x86_64'];
/** The formulae a drift report marks as the TLS stack (closed list). */
export const TLS_STACK = ['gnutls', 'nettle', 'p11-kit', 'openssl@3'];
/** The environment of every brew call of the release build (homebrew/core pinned, never moved). */
export const PINNED_ENV = {
  HOMEBREW_NO_AUTO_UPDATE: '1',
  HOMEBREW_NO_INSTALL_FROM_API: '1',
  HOMEBREW_NO_INSTALL_CLEANUP: '1',
  HOMEBREW_NO_INSTALLED_DEPENDENTS_CHECK: '1',
};
export const MAX_LOCK_BYTES = 65536;
export const MAX_ROWS = 506;
export const LOCK_PATH = join(dirname(fileURLToPath(import.meta.url)), '..', '..', 'packaging', 'brew-lock.txt');
export const HEADER = [
  '# Bundled Homebrew formulae, locked (task 034.05, ADR 0018). Written by',
  '# `node scripts/release/brew-lock.mjs --update`; do not edit by hand. Bump: docs/release.md.',
  '# Columns: formula, version (no revision), arch, source (bottle:<tag> or source), sha256.',
];

const HEX40 = /^[0-9a-f]{40}$/;
const HEX64 = /^[0-9a-f]{64}$/;

/** True when `v` is a lock version. */
export const isLockVersion = (v) => typeof v === 'string' && v.length <= 64 && LOCK_VERSION.test(v) && !v.includes('..');
const isName = (n) => typeof n === 'string' && n.length <= 64 && FORMULA_NAME.test(n);

/** True when `source` is an allowed source field for `arch`. */
export function isSource(source, arch) {
  if (source === 'source' || source === 'bottle:all') return true;
  if (typeof source !== 'string' || !source.startsWith('bottle:')) return false;
  const tag = source.slice('bottle:'.length);
  const m = arch === 'arm64' ? /^arm64_([a-z_]+)$/.exec(tag) : /^([a-z_]+)$/.exec(tag);
  return m !== null && Object.hasOwn(MACOS, m[1]);
}

const order = (a, b) => (a.formula !== b.formula ? (a.formula < b.formula ? -1 : 1) : a.arch < b.arch ? -1 : a.arch > b.arch ? 1 : 0);

/** {core, rows:[{formula, version, arch, source, sha256}]} of a lock text; throws on any other shape. */
export function parseLock(text) {
  if (typeof text !== 'string') throw new Error('line 0: not text');
  if (Buffer.byteLength(text, 'latin1') > MAX_LOCK_BYTES) throw new Error(`line 0: larger than ${MAX_LOCK_BYTES} bytes`);
  for (let i = 0; i < text.length; i++) {
    const c = text.charCodeAt(i);
    if (!(c === 9 || c === 10 || (c >= 0x20 && c <= 0x7e))) {
      const line = text.slice(0, i).split('\n').length;
      throw new Error(`line ${line}: a byte outside ASCII 0x20-0x7e, TAB and LF`);
    }
  }
  if (!text.endsWith('\n')) throw new Error('line 0: does not end with a newline');
  const lines = text.slice(0, -1).split('\n');
  let core = null;
  const rows = [];
  lines.forEach((l, i) => {
    const n = i + 1;
    if (core === null) {
      if (l === '#' || l.startsWith('# ')) return;
      const f = l.split('\t');
      if (f.length !== 2 || f[0] !== 'core') throw new Error(`line ${n}: expected a comment or core<TAB><commit>`);
      if (!HEX40.test(f[1])) throw new Error(`line ${n}: core is not a 40-hex commit`);
      core = f[1];
      return;
    }
    const f = l.split('\t');
    if (f.length !== 5) throw new Error(`line ${n}: a row has 5 fields, not ${f.length}`);
    const [formula, version, arch, source, sha256] = f;
    if (!isName(formula)) throw new Error(`line ${n}: '${formula}' is not a formula name`);
    if (!isLockVersion(version)) throw new Error(`line ${n}: '${version}' is not a lock version`);
    if (!ARCHS.includes(arch)) throw new Error(`line ${n}: arch '${arch}' is not arm64 or x86_64`);
    if (!isSource(source, arch)) throw new Error(`line ${n}: source '${source}' is not source, bottle:all or a ${arch} bottle tag`);
    if (!HEX64.test(sha256)) throw new Error(`line ${n}: sha256 is not 64 lowercase hex`);
    const row = { formula, version, arch, source, sha256 };
    const prev = rows[rows.length - 1];
    if (prev && order(prev, row) >= 0) throw new Error(`line ${n}: rows out of order or duplicate (${formula} ${arch})`);
    if (prev && prev.formula === formula && prev.version !== version) throw new Error(`line ${n}: ${formula} has two versions`);
    rows.push(row);
  });
  if (core === null) throw new Error('line 0: no core line');
  if (rows.length === 0) throw new Error('line 0: no rows');
  if (rows.length > MAX_ROWS) throw new Error(`line 0: more than ${MAX_ROWS} rows`);
  for (const a of ARCHS) if (!rows.some((r) => r.formula === 'openconnect' && r.arch === a)) throw new Error(`line 0: no openconnect row for ${a}`);
  return { core, rows };
}

/** The lock text of {core, rows}: the fixed header, core, the rows sorted. */
export function formatLock({ core, rows }) {
  const sorted = [...rows].sort(order);
  return `${[...HEADER, `core\t${core}`, ...sorted.map((r) => [r.formula, r.version, r.arch, r.source, r.sha256].join('\t'))].join('\n')}\n`;
}

/** The repo's lock: {core, rows, text}; throws `packaging/brew-lock.txt …` on any refusal. */
export function readLock(path = LOCK_PATH) {
  let st;
  try {
    st = lstatSync(path);
  } catch {
    st = null;
  }
  if (!st || !st.isFile()) throw new Error('packaging/brew-lock.txt is not a regular file');
  const text = readFileSync(path, 'latin1');
  try {
    return { ...parseLock(text), text };
  } catch (e) {
    throw new Error(`packaging/brew-lock.txt ${e.message}`);
  }
}

/** sha256 hex of the lock's bytes. */
export const lockHash = (text) => createHash('sha256').update(Buffer.from(text, 'latin1')).digest('hex');

/** Compares two Homebrew versions part by part (digit runs numerically, other parts as text). */
export function versionCompare(a, b) {
  const pa = a.split(/[._-]/);
  const pb = b.split(/[._-]/);
  for (let i = 0; i < Math.max(pa.length, pb.length); i++) {
    const x = pa[i] ?? '';
    const y = pb[i] ?? '';
    if (x === y) continue;
    if (/^[0-9]+$/.test(x) && /^[0-9]+$/.test(y)) return Number(x) - Number(y);
    return x < y ? -1 : 1;
  }
  return 0;
}

/** The macOS name of a bottle tag of `arch`, or null (another arch, Linux, `all`, a name off MACOS). */
function tagMacos(tag, arch) {
  const m = arch === 'arm64' ? /^arm64_([a-z_]+)$/.exec(tag) : /^([a-z_]+)$/.exec(tag);
  return m && Object.hasOwn(MACOS, m[1]) ? m[1] : null;
}

/**
 * The artifact Homebrew installs on the `arch` build runner from a formula's JSON (its rule:
 * the exact tag, else `all`, else the first same-arch tag of `bottle.stable.files` whose macOS is at
 * most the target's; none → the source tarball). Returns {source, sha256}; throws on a malformed
 * sha256 or a missing source checksum.
 */
export function chooseArtifact(doc, arch) {
  const target = TARGETS[arch];
  const files = doc?.bottle?.stable?.files;
  const pick = (tag) => {
    const sha = files[tag]?.sha256;
    if (!HEX64.test(sha ?? '')) throw new Error(`bottle ${tag} has no 64-hex sha256`);
    return { source: `bottle:${tag}`, sha256: sha };
  };
  if (files !== null && typeof files === 'object' && !Array.isArray(files)) {
    if (Object.hasOwn(files, target.tag)) return pick(target.tag);
    if (Object.hasOwn(files, 'all')) return pick('all');
    for (const tag of Object.keys(files)) {
      const m = tagMacos(tag, arch);
      if (m !== null && MACOS[m] <= target.macos) return pick(tag);
    }
  }
  const sum = doc?.urls?.stable?.checksum;
  if (!HEX64.test(sum ?? '')) throw new Error('no bottle for this arch and no 64-hex source checksum');
  return { source: 'source', sha256: sum };
}

/** Dependency fields of Homebrew's formula JSON: included, skipped (closed lists, D4). */
const DEP_INCLUDED = ['dependencies', 'recommended_dependencies', 'no_linkage_dependencies'];
const DEP_SKIPPED = ['build_dependencies', 'test_dependencies', 'optional_dependencies'];
const DEP_KNOWN = [...DEP_INCLUDED, ...DEP_SKIPPED, 'head_dependencies'];
/** The uses_from_macos tags of an object entry that make it a non-runtime use (closed list). */
const USE_SKIPPED = ['build', 'test'];
const isStrings = (v) => Array.isArray(v) && v.every((x) => typeof x === 'string');

function checkDepKeys(obj, where) {
  for (const k of Object.keys(obj)) if (k.endsWith('dependencies') && !DEP_KNOWN.includes(k)) throw new Error(`${where}: unknown dependency field ${k}`);
  for (const k of [...DEP_INCLUDED, ...DEP_SKIPPED]) if (k in obj && !isStrings(obj[k])) throw new Error(`${where}: ${k} is not a list of names`);
  if ('head_dependencies' in obj && obj.head_dependencies !== null && (typeof obj.head_dependencies !== 'object' || Array.isArray(obj.head_dependencies))) {
    throw new Error(`${where}: head_dependencies is not an object`);
  }
}

/** The runtime dependency names of a formula JSON on the `arch` build runner (D4's field table). */
export function runtimeDeps(doc, arch) {
  checkDepKeys(doc, doc.name);
  const vars = doc.variations;
  if (vars !== undefined && vars !== null && (typeof vars !== 'object' || Array.isArray(vars))) throw new Error(`${doc.name}: variations is not an object`);
  const v = vars?.[TARGETS[arch].tag];
  if (v !== undefined && (v === null || typeof v !== 'object' || Array.isArray(v))) throw new Error(`${doc.name}: variations.${TARGETS[arch].tag} is not an object`);
  if (v) checkDepKeys(v, `${doc.name} variations.${TARGETS[arch].tag}`);
  const field = (k) => (v && k in v ? v[k] : doc[k]);
  const out = [];
  for (const k of DEP_INCLUDED) for (const n of field(k) ?? []) out.push(n);
  const uses = field('uses_from_macos') ?? [];
  const bounds = field('uses_from_macos_bounds') ?? [];
  if (!Array.isArray(uses) || !Array.isArray(bounds)) throw new Error(`${doc.name}: uses_from_macos is not a list`);
  uses.forEach((u, i) => {
    if (u !== null && typeof u === 'object' && !Array.isArray(u)) {
      // A build or test use: {<name>: <tag> or [<tag>…]}, each tag in USE_SKIPPED (closed list);
      // any other shape or tag is refused, never read as "not runtime".
      const ks = Object.keys(u);
      const tags = ks.length === 1 ? [u[ks[0]]].flat() : [];
      if (ks.length !== 1 || !isName(ks[0]) || tags.length === 0 || !tags.every((t) => USE_SKIPPED.includes(t))) {
        throw new Error(`${doc.name}: uses_from_macos entry ${JSON.stringify(u)} is not {<name>: build|test}`);
      }
      return;
    }
    if (typeof u !== 'string') throw new Error(`${doc.name}: uses_from_macos entry is not a name`);
    const b = bounds[i];
    if (b === undefined || b === null) return;
    if (typeof b !== 'object' || Array.isArray(b)) throw new Error(`${doc.name}: uses_from_macos_bounds entry is not an object`);
    const keys = Object.keys(b);
    if (keys.length === 0) return;
    if (keys.length !== 1 || keys[0] !== 'since' || !Object.hasOwn(MACOS, b.since)) throw new Error(`${doc.name}: uses_from_macos_bounds entry ${JSON.stringify(b)} is not {since: <macOS>}`);
    if (MACOS[b.since] > TARGETS[arch].macos) out.push(u);
  });
  for (const n of out) if (!isName(n)) throw new Error(`${doc.name}: dependency name '${n}' is not a formula name`);
  return [...new Set(out)];
}

/** Checks one API document; throws naming the problem. */
function checkDoc(doc, name) {
  if (doc === null || typeof doc !== 'object' || Array.isArray(doc)) throw new Error('not a JSON object');
  if (doc.name !== name) throw new Error(`name is '${doc.name}', not '${name}'`);
  if (!isLockVersion(doc.versions?.stable)) throw new Error(`versions.stable '${doc.versions?.stable}' is not a lock version`);
  if (!Number.isInteger(doc.revision) || doc.revision < 0) throw new Error('revision is not an integer >= 0');
  if (!HEX40.test(doc.tap_git_head ?? '')) throw new Error('tap_git_head is not a 40-hex commit');
}

export const ROOT_FORMULA = 'openconnect';
export const MAX_FORMULAE = 253;

/**
 * The lock Homebrew's API describes now: `getDoc(name)` resolves to a formula's API JSON (or
 * rejects). Returns {core, rows, closures: {arm64, x86_64}, docs: Map}; throws `<formula>: <reason>`.
 */
export async function computeLock(getDoc) {
  const docs = new Map();
  const load = async (name) => {
    if (docs.has(name)) return docs.get(name);
    let doc;
    try {
      doc = await getDoc(name);
      checkDoc(doc, name);
    } catch (e) {
      throw new Error(`${name}: ${e.message}`);
    }
    docs.set(name, doc);
    return doc;
  };
  const closures = {};
  for (const arch of ARCHS) {
    const seen = [ROOT_FORMULA];
    for (let i = 0; i < seen.length; i++) {
      const doc = await load(seen[i]);
      let deps;
      try {
        deps = runtimeDeps(doc, arch);
      } catch (e) {
        throw new Error(`${seen[i]}: ${e.message.replace(`${seen[i]}: `, '')}`);
      }
      for (const d of deps) if (!seen.includes(d)) seen.push(d);
      if (seen.length > MAX_FORMULAE) throw new Error(`${ROOT_FORMULA}: more than ${MAX_FORMULAE} formulae in the closure`);
    }
    closures[arch] = seen;
  }
  const heads = new Set([...docs.values()].map((d) => d.tap_git_head));
  if (heads.size !== 1) throw new Error(`${ROOT_FORMULA}: Homebrew's API moved during the run (tap_git_head differs between formulae); run again`);
  const rows = [];
  for (const arch of ARCHS) {
    for (const name of closures[arch]) {
      const doc = docs.get(name);
      let art;
      try {
        art = chooseArtifact(doc, arch);
      } catch (e) {
        throw new Error(`${name}: ${e.message}`);
      }
      rows.push({ formula: name, version: doc.versions.stable, arch, source: art.source, sha256: art.sha256 });
    }
  }
  rows.sort(order);
  return { core: [...heads][0], rows, closures, docs };
}

/** GET `url` as JSON: status 200, at most `maxBytes` bytes, within `timeoutMs`; throws otherwise. */
export async function fetchDoc(url, { timeoutMs, maxBytes }) {
  const signal = AbortSignal.timeout(timeoutMs);
  try {
    const res = await fetch(url, { signal, redirect: 'error', headers: { accept: 'application/json' } });
    if (res.status !== 200) {
      await res.body?.cancel();
      throw new Error(`HTTP ${res.status}`);
    }
    const reader = res.body.getReader();
    const parts = [];
    let size = 0;
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      size += value.length;
      if (size > maxBytes) {
        await reader.cancel();
        throw new Error(`the answer is larger than ${maxBytes} bytes`);
      }
      parts.push(value);
    }
    const text = Buffer.concat(parts).toString('utf8');
    try {
      return JSON.parse(text);
    } catch {
      throw new Error('the answer is not JSON');
    }
  } catch (e) {
    if (e?.name === 'TimeoutError' || e?.name === 'AbortError' || signal.aborted) throw new Error(`timed out after ${timeoutMs} ms`);
    throw e;
  }
}
