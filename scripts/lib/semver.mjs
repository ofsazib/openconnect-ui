// The one version grammar of the release scripts (task 034): `X.Y.Z`, each part `0` or a number
// without a leading zero of at most 9 digits; no `v`, no pre-release, no build metadata, no
// whitespace. Zero dependencies; Node >= 20.

const VERSION = /^(0|[1-9][0-9]{0,8})\.(0|[1-9][0-9]{0,8})\.(0|[1-9][0-9]{0,8})$/;

/** `{major, minor, patch}` for a string of the grammar above; `null` for anything else. */
export function parseVersion(text) {
  if (typeof text !== 'string') return null;
  const m = VERSION.exec(text);
  if (!m) return null;
  return { major: Number(m[1]), minor: Number(m[2]), patch: Number(m[3]) };
}

/** -1, 0 or 1 as `a` is lower than, equal to or greater than `b` (parsed versions). */
export function compare(a, b) {
  for (const k of ['major', 'minor', 'patch']) {
    if (a[k] !== b[k]) return a[k] < b[k] ? -1 : 1;
  }
  return 0;
}

/** `X.Y.Z` of a parsed version. */
export function format(v) {
  return `${v.major}.${v.minor}.${v.patch}`;
}
