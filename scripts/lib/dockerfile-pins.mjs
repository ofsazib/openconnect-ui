// The make it image pin check (task 016, plan G6), used by scripts/tests/it-dockerfile.test.mjs.
//
// checkDockerfile(text) parses a Dockerfile by its grammar and returns one `line N: reason`
// string per refusal ([] = passes). The split into logical lines follows Docker's rules below;
// where Docker would skip a line inside a continuation, the checker refuses it (fix round 2):
//   - every character is printable ASCII (0x20-0x7e) or a tab; a CR only directly before the
//     LF; any other character is refused (`character 0x..`);
//   - a physical line continues into the next iff it ends in `\` (as in Docker, also `\\`; that
//     one `\` is dropped); a `\` followed by spaces or tabs at the end of a line is refused, so
//     the result never depends on how Docker treats that trailing whitespace;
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
//   - `COPY <relative source> <absolute destination>`: two words, no flag, no `..` part;
//   - `EXPOSE 443/tcp`; `CMD` as a JSON array of strings, each one word of [A-Za-z0-9._/=:,+-];
//   - `RUN` in shell form with no flag and none of ' " ` $( ; < > or a single & or ||, split into
//     segments at `&&` and `|` words; each segment is one of:
//       apt-get update
//       apt-get install [-y] [--no-install-recommends] name=V ... (V: a literal as above, or
//         exactly ${NAME} of an ARG declared after FROM)
//       rm [-f|-rf] <absolute path>...      mkdir [-p] <absolute path>...
//       chmod <octal mode> <absolute path>...
//       openssl <words of [A-Za-z0-9._/=:,+-]>...
//       . /tmp/it-user.env
//       printf %s\\n%s\\n $IT_PASSWORD $IT_PASSWORD   (only directly before `|`)
//       ocpasswd -c /etc/ocserv/ocpasswd $IT_USER     (only directly after that `|`)
// Known limit: `docker build --build-arg` can override an ARG; scripts/it.sh passes none.

const INSTRUCTIONS = new Set(['FROM', 'ARG', 'RUN', 'COPY', 'EXPOSE', 'CMD']);
const FROM_REF = /^[a-z0-9][a-z0-9._/-]*(:[A-Za-z0-9._-]+)?@sha256:[0-9a-f]{64}$/;
const LITERAL = /^[0-9A-Za-z.+~:-]+$/;
const ARG_DECL = /^([A-Z_][A-Z0-9_]*)=(.*)$/;
const ARG_REF = /^\$\{([A-Z_][A-Z0-9_]*)\}$/;
const PACKAGE = /^([a-z0-9][a-z0-9+.-]*)=(.*)$/;
const ABS_PATH = /^\/[A-Za-z0-9._/*-]+$/;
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

const same = (a, b) => a.length === b.length && a.every((w, i) => w === b[i]);
const noDotDot = (p) => !p.split('/').includes('..');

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
function logicalLines(text) {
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
    if (current === null) {
      if (trimmed === '') return;
      if (trimmed.startsWith('#')) {
        if (DIRECTIVE.test(trimmed)) errors.push(`line ${i + 1}: parser directive refused`);
        return;
      }
      current = { line: i + 1, text: '' };
    } else if (trimmed === '' || trimmed.startsWith('#')) {
      // Docker skips this line and keeps joining; the checker refuses it and does the same.
      errors.push(`line ${i + 1}: a blank or comment line inside a continuation refused`);
      return;
    }
    if (TRAILING_AFTER_ESCAPE.test(raw)) {
      errors.push(`line ${i + 1}: spaces or tabs after the continuation \\ refused`);
    }
    if (CONTINUATION.test(raw)) {
      current.text += `${raw.replace(CONTINUATION, '').trim()} `;
    } else {
      current.text += trimmed;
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
      const bad = operands.find((p) => !ABS_PATH.test(p) || !noDotDot(p));
      return bad === undefined ? null : `${cmd} path ${bad} refused`;
    }
    case 'openssl': {
      const bad = rest.find((w) => !OPENSSL_WORD.test(w));
      return bad === undefined ? null : `openssl word ${bad} refused`;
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

function checkRun(argText, args) {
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

/** Refusals of `text` as `line N: reason`; [] when it passes. */
export function checkDockerfile(text) {
  const { lines, errors } = logicalLines(text);
  const args = new Set();
  let froms = 0;
  for (const { line, text: logical } of lines) {
    const m = /^(\S+)\s*([\s\S]*)$/.exec(logical);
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
        const err = checkRun(rest, args);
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
