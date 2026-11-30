// The make it image pin check (task 016, plan G6), used by scripts/tests/it-dockerfile.test.mjs.
//
// checkDockerfile(text, files) parses a Dockerfile by its grammar and returns one `line N: reason`
// string per refusal ([] = passes); `files` maps a build-context file name to its text (only
// `it-user.env` is read). checkBuildContext(dir) reads `dir/Dockerfile` and `dir/it-user.env` and
// checks them. Logical lines are built the way Docker builds them, and every continuation whose
// result could depend on that join is refused (fix rounds 2 and 3):
//   - every character is printable ASCII (0x20-0x7e) or a tab; a CR only directly before the
//     LF; any other character is refused (`character 0x..`);
//   - a physical line continues into the next iff it ends in `\` (as in Docker, also `\\`); a
//     `\` followed by spaces or tabs at the end of a line is refused;
//   - a continued line passes only when a space or tab stands directly before its final `\`
//     and the next physical line starts with a space or tab; any other continuation is refused;
//   - the join is Docker's (016-log-rev-r2.md, docker-proven): the first physical line loses its
//     leading spaces and tabs, the final `\` is dropped and the next physical line is appended
//     unchanged (no character added or removed); with the rule above the words are the same
//     whether a join adds a space or not;
//   - outside a continuation, blank lines and comment lines are dropped; inside one, a blank,
//     whitespace-only or comment line is refused (Docker would skip it and keep joining);
//   - a file that ends inside a continuation is refused;
//   - each logical line is an instruction keyword, case-insensitive, and its arguments.
// What passes (closed lists; everything else is refused):
//   - comments that are not parser directives (`# name=value`) and hold no `nosemgrep` (any
//     case), except the one semgrep exemption: exactly
//     `# nosemgrep: dockerfile.security.missing-user.missing-user` on the physical line directly
//     before a CMD instruction (ocserv's main process needs root for the tun devices);
//   - exactly one `FROM <name>[:<tag>]@sha256:<64 hex>` (the digest decides; the tag is a label), first, with nothing after the reference;
//   - after it: `ARG NAME=<literal>` (literal: [0-9A-Za-z.+~:-]+);
//   - `COPY <relative source> <absolute destination>`: two words, no flag, no `..` part; a
//     destination that is /tmp/it-user.env or one of its parent directories (`/`, `/tmp`, after
//     dropping empty and `.` parts) passes only as exactly `COPY it-user.env /tmp/it-user.env`;
//   - `EXPOSE 443/tcp`; `CMD` as a JSON array of strings, each one word of [A-Za-z0-9._/=:,+-];
//   - `RUN` in shell form with no flag and none of ' " ` $( ; < > or a single & or ||, split into
//     segments at `&&` and `|` words; each segment is one of:
//       apt-get update
//       apt-get install [-y] [--no-install-recommends] name=V ... (V: a literal as above, or
//         exactly ${NAME} of an ARG declared after FROM)
//       rm [-f|-rf] <absolute path>...      (`*` only here)
//       mkdir [-p] <absolute path>...       chmod <octal mode> <absolute path>...
//       openssl <words of [A-Za-z0-9._/=:,+-]>...
//       . /tmp/it-user.env   (only as the first segment of the RUN directly after
//         `COPY it-user.env /tmp/it-user.env`, and only when `files['it-user.env']` passes the
//         fixture rule below)
//       printf %s\\n%s\\n $IT_PASSWORD $IT_PASSWORD   (only directly before `|`)
//       ocpasswd -c /etc/ocserv/ocpasswd $IT_USER     (only directly after that `|`)
//     and no mkdir, chmod or openssl word names /tmp/it-user.env (resolved against `/`).
//   - the sourced it-user.env follows crates/it/src/fixture.rs `parse`: exactly the lines
//     `IT_USER=it-user` and `IT_PASSWORD=<24 of A-Za-z0-9>`, each once, in either order, LF line
//     ends, an optional final LF; anything else is refused (its refusals quote no value from it).
// Known limit: `docker build --build-arg` can override an ARG; scripts/it.sh passes none.

import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';

const INSTRUCTIONS = new Set(['FROM', 'ARG', 'RUN', 'COPY', 'EXPOSE', 'CMD']);
const FROM_REF = /^[a-z0-9][a-z0-9._/-]*(:[A-Za-z0-9._-]+)?@sha256:[0-9a-f]{64}$/;
const LITERAL = /^[0-9A-Za-z.+~:-]+$/;
const ARG_DECL = /^([A-Z_][A-Z0-9_]*)=(.*)$/;
const ARG_REF = /^\$\{([A-Z_][A-Z0-9_]*)\}$/;
const PACKAGE = /^([a-z0-9][a-z0-9+.-]*)=(.*)$/;
const ABS_PATH = /^\/[A-Za-z0-9._/*-]+$/;
const ABS_PATH_NO_GLOB = /^\/[A-Za-z0-9._/-]+$/;
const COPY_SRC = /^[A-Za-z0-9_-][A-Za-z0-9._-]*$/;
const COPY_DEST = /^\/[A-Za-z0-9._/-]*$/;
const OPENSSL_WORD = /^[A-Za-z0-9._/=:,+-]+$/;
const CMD_WORD = /^[A-Za-z0-9._/=:,+-]+$/;
const CONTINUATION = /\\[ \t]*$/;
const TRAILING_AFTER_ESCAPE = /\\[ \t]+$/;
const DIRECTIVE = /^#\s*[A-Za-z_][A-Za-z0-9_]*\s*=/;
const NOSEMGREP = '# nosemgrep: dockerfile.security.missing-user.missing-user';
const FORBIDDEN = ["'", '"', '`', '$(', ';', '<', '>'];
const PRINTF = ['printf', '%s\\\\n%s\\\\n', '$IT_PASSWORD', '$IT_PASSWORD'];
const OCPASSWD = ['ocpasswd', '-c', '/etc/ocserv/ocpasswd', '$IT_USER'];
const DOT = ['.', '/tmp/it-user.env'];
const ENV_PATH = ['tmp', 'it-user.env'];
const ENV_SOURCE = 'it-user.env';
const ENV_COPY = ['it-user.env', '/tmp/it-user.env'];
const FIXTURE_USER = 'it-user';
const FIXTURE_PASSWORD = /^[A-Za-z0-9]{24}$/;

const same = (a, b) => a.length === b.length && a.every((w, i) => w === b[i]);
const noDotDot = (p) => !p.split('/').includes('..');

/** The parts of `word` as a path resolved against `/` (empty and `.` parts dropped, `..` popped). */
function resolveParts(word) {
  const parts = [];
  for (const p of word.split('/')) {
    if (p === '' || p === '.') continue;
    if (p === '..') parts.pop();
    else parts.push(p);
  }
  return parts;
}
const namesEnvFile = (word) => same(resolveParts(word), ENV_PATH);
/** True when `dest` is /tmp/it-user.env or a directory above it. */
const coversEnvFile = (dest) => {
  const parts = resolveParts(dest);
  return parts.length <= ENV_PATH.length && parts.every((p, i) => p === ENV_PATH[i]);
};

/**
 * Refusals of the sourced fixture file, by crates/it/src/fixture.rs `parse`'s rule: exactly
 * `IT_USER=it-user` and `IT_PASSWORD=<24 of A-Za-z0-9>`, each once, LF line ends, an optional
 * final LF. Messages name a line number and the rule, never a value.
 */
export function fixtureErrors(text) {
  const lines = text.split('\n');
  if (lines.at(-1) === '') lines.pop();
  const errors = [];
  const seen = new Set();
  lines.forEach((line, i) => {
    const eq = line.indexOf('=');
    const key = eq < 0 ? null : line.slice(0, eq);
    const value = eq < 0 ? null : line.slice(eq + 1);
    const ok = (key === 'IT_USER' && value === FIXTURE_USER) || (key === 'IT_PASSWORD' && FIXTURE_PASSWORD.test(value));
    if (!ok) errors.push(`it-user.env line ${i + 1}: not IT_USER=it-user or IT_PASSWORD=<24 of A-Za-z0-9>`);
    else if (seen.has(key)) errors.push(`it-user.env line ${i + 1}: ${key} twice`);
    else seen.add(key);
  });
  for (const key of ['IT_USER', 'IT_PASSWORD']) if (!seen.has(key)) errors.push(`it-user.env: ${key} missing`);
  return errors;
}

/** Refusals for any character outside printable ASCII and tab, or a CR not directly before the LF. */
function charsetErrors(physical) {
  const errors = [];
  physical.forEach((raw, i) => {
    for (let j = 0; j < raw.length; j += 1) {
      const c = raw.codePointAt(j);
      const ok = (c >= 0x20 && c <= 0x7e) || c === 0x09 || (c === 0x0d && j === raw.length - 1);
      if (!ok) {
        errors.push(`line ${i + 1}: character 0x${c.toString(16).padStart(2, '0')} refused (printable ASCII, tab and CRLF only)`);
        return;
      }
    }
  });
  return errors;
}

/** Logical lines: `{ line, text }`, `line` the 1-based number of its first physical line. */
export function logicalLines(text) {
  const out = [];
  let current = null;
  const physical = text.split('\n');
  const errors = charsetErrors(physical);
  physical.forEach((rawLine, i) => {
    const raw = rawLine.endsWith('\r') ? rawLine.slice(0, -1) : rawLine;
    const trimmed = raw.trim();
    if (trimmed.startsWith('#') && /nosemgrep/i.test(trimmed)) {
      const next = (physical[i + 1] ?? '').trim();
      if (trimmed !== NOSEMGREP || !/^CMD\s/i.test(next)) {
        errors.push(`line ${i + 1}: nosemgrep refused (only the missing-user exemption, directly before CMD)`);
      }
      if (current === null) return;
    }
    let piece = raw;
    if (current === null) {
      if (trimmed === '') return;
      if (trimmed.startsWith('#')) {
        if (DIRECTIVE.test(trimmed)) errors.push(`line ${i + 1}: parser directive refused`);
        return;
      }
      current = { line: i + 1, text: '' };
      piece = raw.replace(/^[ \t]+/, ''); // Docker trims the first line's leading whitespace
    } else if (trimmed === '' || trimmed.startsWith('#')) {
      // Docker skips this line and keeps joining; the checker refuses it and does the same.
      errors.push(`line ${i + 1}: a blank or comment line inside a continuation refused`);
      return;
    } else if (!/^[ \t]/.test(raw)) {
      errors.push(`line ${i + 1}: a continued line must start with a space or tab`);
    }
    if (TRAILING_AFTER_ESCAPE.test(raw)) {
      errors.push(`line ${i + 1}: spaces or tabs after the continuation \\ refused`);
    }
    if (CONTINUATION.test(raw)) {
      const body = piece.replace(CONTINUATION, '');
      if (!/[ \t]$/.test(body)) {
        errors.push(`line ${i + 1}: a space or tab must stand directly before the continuation \\`);
      }
      current.text += body; // Docker's join: the \ dropped, the next line appended unchanged
    } else {
      current.text += piece;
      out.push(current);
      current = null;
    }
  });
  if (current !== null) {
    errors.push(`line ${physical.length}: the file ends inside a continuation`);
    out.push(current);
  }
  return { lines: out, errors };
}

function checkSegment(words, args) {
  const [cmd, ...rest] = words;
  switch (cmd) {
    case 'apt-get': {
      if (same(words, ['apt-get', 'update'])) return null;
      if (rest[0] !== 'install') return `apt-get ${rest[0] ?? ''} refused (update, install only)`;
      let packages = 0;
      for (const w of rest.slice(1)) {
        if (w === '-y' || w === '--no-install-recommends') continue;
        const m = PACKAGE.exec(w);
        if (!m) return `package ${w} has no =version`;
        const ref = ARG_REF.exec(m[2]);
        if (ref) {
          if (!args.has(ref[1])) return `version \${${ref[1]}} names no ARG declared after FROM`;
        } else if (!LITERAL.test(m[2])) {
          return `version of ${m[1]} is not a literal`;
        }
        packages += 1;
      }
      return packages > 0 ? null : 'apt-get install without a package';
    }
    case 'rm':
    case 'mkdir':
    case 'chmod': {
      const flags = { rm: ['-f', '-rf'], mkdir: ['-p'], chmod: [] }[cmd];
      let operands = rest.filter((w) => !flags.includes(w));
      if (cmd === 'chmod') {
        if (!/^[0-7]{3,4}$/.test(operands[0] ?? '')) return 'chmod needs an octal mode';
        operands = operands.slice(1);
      }
      if (operands.length === 0) return `${cmd} without a path`;
      const pathRule = cmd === 'rm' ? ABS_PATH : ABS_PATH_NO_GLOB;
      const bad = operands.find((p) => !pathRule.test(p) || !noDotDot(p));
      if (bad !== undefined) return `${cmd} path ${bad} refused`;
      if (cmd !== 'rm' && operands.some(namesEnvFile)) return `${cmd} may not touch /tmp/it-user.env`;
      return null;
    }
    case 'openssl': {
      const bad = rest.find((w) => !OPENSSL_WORD.test(w));
      if (bad !== undefined) return `openssl word ${bad} refused`;
      return rest.some(namesEnvFile) ? 'openssl may not touch /tmp/it-user.env' : null;
    }
    case '.':
      return same(words, DOT) ? null : '. sources only /tmp/it-user.env';
    case 'printf':
    case 'ocpasswd':
      return null; // checked with the pipe in checkRun
    default:
      return `command ${cmd} refused`;
  }
}

/**
 * `source`: null when the RUN may not source /tmp/it-user.env, else the refusals of the sourced
 * file (`[]` = it passed the fixture rule).
 */
function checkRun(argText, args, source) {
  if (argText.startsWith('[')) return 'RUN in JSON form refused';
  for (const f of FORBIDDEN) if (argText.includes(f)) return `RUN holds ${f}`;
  const words = argText.split(/\s+/).filter(Boolean);
  if (words.length === 0) return 'empty RUN';
  if (words[0].startsWith('--')) return 'RUN flags refused';
  if (words.some((w) => w.includes('&') && w !== '&&')) return 'RUN holds & or a background job';
  if (words.some((w) => w.includes('|') && w !== '|')) return 'RUN holds ||';
  // Segments with the separator before each.
  const segments = [];
  let cur = [];
  let sep = null;
  for (const w of words) {
    if (w === '&&' || w === '|') {
      segments.push({ sep, words: cur });
      cur = [];
      sep = w;
    } else {
      cur.push(w);
    }
  }
  segments.push({ sep, words: cur });
  for (let i = 0; i < segments.length; i += 1) {
    const s = segments[i];
    if (s.words.length === 0) return 'empty RUN segment';
    if (s.words[0] === '.') {
      if (i !== 0 || source === null) return '. /tmp/it-user.env only first in the RUN directly after COPY it-user.env /tmp/it-user.env';
      if (source.length > 0) return `sourced ${source.join('; ')}`;
    }
    if (s.words.some((w) => w.includes('$')) || s.words[0] === 'printf' || s.words[0] === 'ocpasswd') {
      const isPrintf = same(s.words, PRINTF) && segments[i + 1]?.sep === '|';
      const isOcpasswd = same(s.words, OCPASSWD) && s.sep === '|' && same(segments[i - 1]?.words ?? [], PRINTF);
      const isApt = s.words[0] === 'apt-get';
      if (!isPrintf && !isOcpasswd && !isApt) return `segment ${s.words.join(' ')} refused`;
    }
    if (s.sep === '|' && !same(s.words, OCPASSWD)) return 'a pipe only feeds ocpasswd';
    const err = checkSegment(s.words, args);
    if (err) return err;
  }
  return null;
}

/**
 * Refusals of `text` as `line N: reason`; [] when it passes. `files` maps a build-context file
 * name to its text; only `it-user.env` is read (for the `. /tmp/it-user.env` segment).
 */
export function checkDockerfile(text, files = {}) {
  const { lines, errors } = logicalLines(text);
  const args = new Set();
  let froms = 0;
  let afterEnvCopy = false;
  for (const { line, text: logical } of lines) {
    const prevEnvCopy = afterEnvCopy;
    afterEnvCopy = false;
    const m = /^(\S*)\s*([\s\S]*)$/.exec(logical); // always matches; an empty keyword is refused below
    const keyword = m[1].toUpperCase();
    const rest = m[2].trim();
    const words = rest.split(/\s+/).filter(Boolean);
    const refuse = (why) => errors.push(`line ${line}: ${why}`);
    if (!INSTRUCTIONS.has(keyword)) {
      refuse(`instruction ${m[1]} refused`);
      continue;
    }
    if (keyword !== 'FROM' && froms === 0) {
      refuse(`${keyword} before FROM refused`);
      continue;
    }
    switch (keyword) {
      case 'FROM':
        froms += 1;
        if (froms > 1) refuse('a second FROM refused');
        else if (words.length !== 1 || !FROM_REF.test(words[0])) refuse('FROM must be exactly <name>[:<tag>]@sha256:<64 hex>');
        break;
      case 'ARG': {
        const d = words.length === 1 ? ARG_DECL.exec(words[0]) : null;
        if (!d || !LITERAL.test(d[2])) refuse('ARG needs NAME=<literal default>');
        else args.add(d[1]);
        break;
      }
      case 'COPY':
        if (words.length !== 2 || words[0].startsWith('--')) refuse('COPY must be <source> <destination>, no flag');
        else if (!COPY_SRC.test(words[0]) || !COPY_DEST.test(words[1]) || !noDotDot(words[1])) refuse('COPY source must be relative, destination absolute');
        else if (same(words, ENV_COPY)) afterEnvCopy = true;
        else if (coversEnvFile(words[1])) refuse('only COPY it-user.env /tmp/it-user.env may write /tmp/it-user.env or a directory above it');
        break;
      case 'EXPOSE':
        if (!same(words, ['443/tcp'])) refuse('EXPOSE must be 443/tcp');
        break;
      case 'CMD': {
        let ok = false;
        try {
          const v = JSON.parse(rest);
          ok = Array.isArray(v) && v.length > 0 && v.every((x) => typeof x === 'string' && CMD_WORD.test(x));
        } catch {
          ok = false;
        }
        if (!ok) refuse('CMD must be a JSON array of words of [A-Za-z0-9._/=:,+-]');
        break;
      }
      case 'RUN': {
        let source = null;
        if (prevEnvCopy) {
          const env = Object.hasOwn(files, ENV_SOURCE) ? files[ENV_SOURCE] : null;
          source = typeof env === 'string' ? fixtureErrors(env) : ['it-user.env was not given to the check'];
        }
        const err = checkRun(rest, args, source);
        if (err) refuse(err);
        break;
      }
      default:
        refuse(`instruction ${m[1]} refused`);
    }
  }
  if (froms === 0) errors.push('line 1: no FROM');
  return errors;
}

/** Reads `dir/Dockerfile` and `dir/it-user.env` (the build context) and checks them. */
export function checkBuildContext(dir) {
  const text = readFileSync(join(dir, 'Dockerfile'), 'utf8');
  const env = join(dir, ENV_SOURCE);
  return checkDockerfile(text, existsSync(env) ? { [ENV_SOURCE]: readFileSync(env, 'utf8') } : {});
}
