// Task 047: the profile-merge check of `scripts/app-test.sh --lcov` (the CI coverage job).
// The report step runs `cargo llvm-cov report --failure-mode all`, so llvm-profdata skips a
// `.profraw` it can't read and prints `warning: <file>.profraw: <reason>` on stderr instead of
// failing the merge. This script reads that stderr and the lcov file and passes only when:
// - every stderr line is either not a diagnostic or parses as that one warning shape. Each line is
//   first cleaned (cleanLine: ANSI escape sequences and CR removed); a cleaned line is a diagnostic
//   when it starts, after any leading whitespace, with `warning` or `error` and a colon (any case),
//   or when it names a `.profraw` or `.profdata` file. A diagnostic that does not match WARNING
//   exactly (no leading whitespace, lower-case `warning: `, a `.profraw` file) fails the check;
// - every parsed warning has a reason in UNREADABLE_REASONS (a partial profile: the header of a
//   file whose writer was killed mid-write), and there are at most MAX_UNREADABLE of them;
// - the lcov file holds at least one `SF:` record and every record ends with `end_of_record`.
// Any other reason (a profile format version mismatch, an unknown encoding, ...) fails.
// usage: node scripts/coverage-merge-check.mjs <report-stderr-file> <lcov-file>
// Exit: 0 pass; 1 a check failed; 2 usage or an unreadable input file.
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

export const MAX_UNREADABLE = 1;
export const UNREADABLE_REASONS = ['invalid instrumentation profile data (file header is corrupt)'];

const WARNING = /^warning: (.+\.profraw): (.*)$/;
/** A cleaned line that is a diagnostic (closed list of the two forms; see the header). */
const DIAGNOSTIC = /^\s*(warning|error)\s*:|\.prof(raw|data)\b/i;
/** ANSI escape sequences: CSI (`ESC [ … final`), OSC (`ESC ] … BEL` or `ESC ] … ESC \`), and any other `ESC <char>`. */
const ANSI = /\x1b\[[0-?]*[ -/]*[@-~]|\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)|\x1b[\s\S]?/g;

/** `line` with its ANSI escape sequences and CR characters removed. */
export function cleanLine(line) {
  return line.replace(ANSI, '').replace(/\r/g, '');
}

/** `{ warnings: [{ file, reason }], unparsed: [line] }`: the parsed `.profraw` warnings of
 * llvm-profdata in `stderr`, and the cleaned diagnostic lines that are not of that shape. */
export function classify(stderr) {
  const warnings = [];
  const unparsed = [];
  for (const raw of stderr.split('\n')) {
    const line = cleanLine(raw);
    const m = WARNING.exec(line);
    if (m) warnings.push({ file: m[1], reason: m[2] });
    else if (DIAGNOSTIC.test(line)) unparsed.push(line);
  }
  return { warnings, unparsed };
}

/** The `.profraw` warnings of llvm-profdata in `stderr`: `[{ file, reason }]`. */
export function profileWarnings(stderr) {
  return classify(stderr).warnings;
}

/** The problems of an lcov text (empty list: well formed with at least one record). */
export function lcovProblems(lcov) {
  const lines = lcov.split('\n').map((l) => l.trimEnd());
  const records = lines.filter((l) => l.startsWith('SF:')).length;
  const ends = lines.filter((l) => l === 'end_of_record').length;
  if (records === 0) return ['the lcov file has no SF: record'];
  if (ends !== records) return [`the lcov file has ${records} SF: records but ${ends} end_of_record lines`];
  return [];
}

/** `{ ok, lines }`: the verdict and the lines to print. */
export function check(stderr, lcov) {
  const { warnings, unparsed } = classify(stderr);
  const lines = [];
  let ok = true;
  for (const l of unparsed) lines.push(`coverage: a diagnostic line that is not a partial-profile warning: ${JSON.stringify(l)}`);
  if (unparsed.length > 0) ok = false;
  const refused = warnings.filter((w) => !UNREADABLE_REASONS.includes(w.reason));
  for (const w of refused) lines.push(`coverage: ${w.file}: ${w.reason} (not a partial profile)`);
  if (refused.length > 0) ok = false;
  const skipped = warnings.filter((w) => UNREADABLE_REASONS.includes(w.reason));
  if (skipped.length > MAX_UNREADABLE) {
    ok = false;
    lines.push(`coverage: ${skipped.length} partial profiles, more than ${MAX_UNREADABLE}:`);
  } else if (skipped.length > 0) {
    lines.push(`coverage: skipped ${skipped.length} partial profile (at most ${MAX_UNREADABLE}):`);
  }
  for (const w of skipped) lines.push(`coverage:   ${w.file}`);
  for (const p of lcovProblems(lcov)) {
    ok = false;
    lines.push(`coverage: ${p}`);
  }
  return { ok, lines };
}

function main(argv) {
  if (argv.length !== 2) {
    console.error('usage: node scripts/coverage-merge-check.mjs <report-stderr-file> <lcov-file>');
    return 2;
  }
  let stderr;
  let lcov;
  try {
    stderr = readFileSync(argv[0], 'utf8');
    lcov = readFileSync(argv[1], 'utf8');
  } catch (e) {
    console.error(`coverage: cannot read ${e.path ?? 'an input'}: ${e.code ?? e.message}`);
    return 2;
  }
  const { ok, lines } = check(stderr, lcov);
  for (const l of lines) console.error(l);
  return ok ? 0 : 1;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  process.exitCode = main(process.argv.slice(2));
}
