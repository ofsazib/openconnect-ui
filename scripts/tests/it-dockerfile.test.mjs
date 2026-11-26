// The make it image pins (task 016, plan G6): tests/it/ocserv/Dockerfile's base is pinned by
// digest, each apt package by a literal version, and nothing else pulls an image. The check is
// scripts/lib/dockerfile-pins.mjs (a parse by the Dockerfile grammar with closed allow-lists);
// every refused shape below is defined here, so no detector can know it in advance.
// Run: node --test 'scripts/tests/*.test.mjs' (scripts/app-test.sh runs it in `make test`).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { spawnSync } from 'node:child_process';
import { tmpdir } from 'node:os';
import { fileURLToPath } from 'node:url';
import { dirname, join } from 'node:path';
import { checkDockerfile } from '../lib/dockerfile-pins.mjs';

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..', '..');
const DIGEST = `sha256:${'ab'.repeat(32)}`;
const FROM = `FROM debian@${DIGEST}`;

// A minimal file that passes: each refused case swaps or adds one line.
const BASE = [
  FROM,
  'ARG OCSERV_VERSION=1.1.6-3',
  'RUN apt-get update && apt-get install -y --no-install-recommends ocserv=${OCSERV_VERSION} openssl=3.0.15-1~deb12u1 && rm -rf /var/lib/apt/lists/*',
  'COPY it-user.env /tmp/it-user.env',
  'RUN . /tmp/it-user.env && printf %s\\\\n%s\\\\n $IT_PASSWORD $IT_PASSWORD | ocpasswd -c /etc/ocserv/ocpasswd $IT_USER && rm /tmp/it-user.env',
  'EXPOSE 443/tcp',
  'CMD ["ocserv", "--foreground", "-c", "/etc/ocserv/ocserv.conf"]',
];

test('the real tests/it/ocserv/Dockerfile passes', () => {
  const text = readFileSync(join(ROOT, 'tests', 'it', 'ocserv', 'Dockerfile'), 'utf8');
  assert.deepEqual(checkDockerfile(text), []);
});

test('the minimal passing file passes (the refused cases below differ in one line)', () => {
  assert.deepEqual(checkDockerfile(BASE.join('\n')), []);
});

test('a continuation line, a comment and a blank line pass', () => {
  const text = [FROM, '# a comment', '', 'RUN apt-get update \\', '  && rm -rf /var/lib/apt/lists/*', 'EXPOSE 443/tcp'].join('\n');
  assert.deepEqual(checkDockerfile(text), []);
});

// [name, line that replaces BASE[index] (or is appended when index is null), index]
const REFUSED = [
  ['FROM by tag', 'FROM debian:bookworm-slim', 0],
  ['FROM without tag', 'FROM debian', 0],
  ['FROM with a platform flag', `FROM --platform=linux/arm64 debian@${DIGEST}`, 0],
  ['FROM through an ARG', 'FROM $BASE', 0],
  ['FROM with a short digest', 'FROM debian@sha256:abcd', 0],
  ['FROM with a stage name', `FROM debian@${DIGEST} AS build`, 0],
  ['a second FROM', `FROM debian@${DIGEST}`, null],
  ['ADD of a URL', 'ADD http://x /', null],
  ['an unversioned package', 'RUN apt-get install -y ocserv', 2],
  ['a quoted package', 'RUN apt-get install -y "ocserv=1"', 2],
  ['apt-get upgrade', 'RUN apt-get upgrade', 2],
  ['curl', 'RUN curl x', 2],
  ['wget', 'RUN wget x', 2],
  ['a command substitution in a version', 'RUN apt-get install -y ocserv=$(x)', 2],
  ['HEALTHCHECK', 'HEALTHCHECK CMD true', null],
  ['an unknown instruction', 'MYINSTR x', null],
  ['COPY from an image', 'COPY --from=debian:latest / /', 3],
  ['COPY of an absolute source', 'COPY /etc/x /x', 3],
  ['COPY from the parent', 'COPY ../x /x', 3],
  ['COPY of three words', 'COPY a b c', 3],
  ['COPY to a relative destination', 'COPY a x', 3],
  ['RUN with a mount flag', 'RUN --mount=type=bind,from=alpine,target=/x true', 2],
  ['RUN in JSON form', 'RUN ["sh","-c","x"]', 2],
  ['a wildcard version', 'RUN apt-get install -y ocserv=1.*', 2],
  ['an empty version', 'RUN apt-get install -y ocserv=', 2],
  ['an ARG without a default', 'ARG OCSERV_VERSION', 1],
  ['a version from an undeclared ARG', 'RUN apt-get install -y ocserv=${UNDECLARED}', 2],
  ['a version as $X', 'RUN apt-get install -y ocserv=$OCSERV_VERSION', 2],
  ['a semicolon', 'RUN apt-get update ; curl x', 2],
  ['a $ word in another command', 'RUN echo $HOME', 2],
  ['a $ word in openssl', 'RUN openssl rand $IT_PASSWORD', 2],
  ['EXPOSE 22', 'EXPOSE 22', 5],
  ['CMD in shell form', 'CMD ocserv', 6],
  ['an apt-get option', 'RUN apt-get install -y -o Acquire::x=y ocserv=1', 2],
  ['a pipe into sh', 'RUN printf %s\\\\n%s\\\\n $IT_PASSWORD $IT_PASSWORD | sh', 4],
  ['a background job', 'RUN apt-get update & curl x', 2],
  ['a heredoc', 'RUN <<EOF', 2],
  ['a redirect', 'RUN apt-get update > /x', 2],
  ['an or-list', 'RUN apt-get update || curl x', 2],
  ['a parser directive', '# syntax=docker/dockerfile:1', null],
  ['a lower-case add', 'add http://x /', null],
  ['ENV', 'ENV X=1', null],
];

for (const [name, line, index] of REFUSED) {
  test(`refused: ${name}`, () => {
    const lines = [...BASE];
    if (index === null) lines.push(line);
    else lines[index] = line;
    const errors = checkDockerfile(lines.join('\n'));
    assert.ok(errors.length > 0, `${name} passed`);
    const lineNo = index === null ? lines.length : index + 1;
    assert.ok(errors.some((e) => e.startsWith(`line ${lineNo}:`)), errors.join('\n'));
  });
}

test('an ARG declared before FROM does not count as declared', () => {
  const text = ['ARG V=1', FROM, 'RUN apt-get install -y ocserv=${V}'].join('\n');
  const errors = checkDockerfile(text);
  assert.ok(errors.some((e) => e.startsWith('line 1:')), errors.join('\n'));
});

test('a file without FROM is refused', () => {
  assert.ok(checkDockerfile('EXPOSE 443/tcp').some((e) => e.includes('FROM')));
});

// ---- the one semgrep exemption (final runs fix): `# nosemgrep: <the missing-user rule>` passes only
// on the physical line directly before CMD; every other nosemgrep comment is refused.
const NOSEMGREP = '# nosemgrep: dockerfile.security.missing-user.missing-user';
const CMD_INDEX = 6;

function withLines(edit) {
  const lines = [...BASE];
  edit(lines);
  return checkDockerfile(lines.join('\n'));
}

test('the missing-user exemption directly before CMD passes', () => {
  assert.deepEqual(withLines((l) => l.splice(CMD_INDEX, 0, NOSEMGREP)), []);
});

const REFUSED_NOSEMGREP = [
  ['a bare nosemgrep before CMD', (l) => l.splice(CMD_INDEX, 0, '# nosemgrep')],
  ['another rule before CMD', (l) => l.splice(CMD_INDEX, 0, '# nosemgrep: dockerfile.security.other.other')],
  ['two rules before CMD', (l) => l.splice(CMD_INDEX, 0, `${NOSEMGREP}, dockerfile.security.other.other`)],
  ['the exemption before RUN', (l) => l.splice(2, 0, NOSEMGREP)],
  ['the exemption with a blank line before CMD', (l) => l.splice(CMD_INDEX, 0, NOSEMGREP, '')],
  ['the exemption with another comment before CMD', (l) => l.splice(CMD_INDEX, 0, NOSEMGREP, '# x')],
  ['the exemption at the end', (l) => l.push(NOSEMGREP)],
  ['nosemgrep in upper case', (l) => l.splice(CMD_INDEX, 0, '# NOSEMGREP: x')],
];

for (const [name, edit] of REFUSED_NOSEMGREP) {
  test(`refused: ${name}`, () => {
    const errors = withLines(edit);
    assert.ok(errors.some((e) => e.includes('nosemgrep')), errors.join('\n'));
  });
}

// semgrep itself (the rule pack `make security` uses): the real Dockerfile passes, and fails
// without its exemption line. Needs `make security-db`; skipped naming it otherwise.
const SEMGREP_DIR = join(ROOT, '.security-db', 'semgrep');
const hasSemgrep =
  existsSync(join(SEMGREP_DIR, 'owasp-top-ten.yml')) && spawnSync('semgrep', ['--version'], { encoding: 'utf8' }).status === 0;
const needSemgrep = hasSemgrep ? false : 'semgrep or its rules are missing: run make host-tools and make security-db';

function semgrep(file) {
  return spawnSync(
    'semgrep',
    ['scan', '--metrics=off', '--disable-version-check', '--error', '--quiet', '--config', join(SEMGREP_DIR, 'owasp-top-ten.yml'), file],
    {
      encoding: 'utf8',
      env: {
        ...process.env,
        SEMGREP_SETTINGS_FILE: join(SEMGREP_DIR, 'settings.yml'),
        SEMGREP_ENABLE_VERSION_CHECK: '0',
        SEMGREP_SEND_METRICS: 'off',
      },
    },
  );
}

test('semgrep: the real Dockerfile passes; without its exemption it fails on missing-user', { skip: needSemgrep }, () => {
  const real = join(ROOT, 'tests', 'it', 'ocserv', 'Dockerfile');
  const ok = semgrep(real);
  assert.equal(ok.status, 0, `${ok.stdout}${ok.stderr}`);
  const dir = mkdtempSync(join(tmpdir(), 'ocui-it-semgrep-'));
  try {
    const bare = join(dir, 'Dockerfile');
    writeFileSync(bare, readFileSync(real, 'utf8').split('\n').filter((l) => !l.includes('nosemgrep')).join('\n'));
    const r = semgrep(bare);
    assert.equal(r.status, 1, `${r.stdout}${r.stderr}`);
    assert.match(r.stdout, /missing-user/);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

// ---- review r1-sec F1: the logical-line split follows Docker's -----------------------------------
// Docker skips a blank or comment line inside a `\` continuation and keeps joining, so such a line
// once split one Docker instruction into two for the checker (a CMD line then ran `$(…)` inside
// the RUN). Every gap line inside a continuation is now refused; the heads and gaps are defined here.
const PAYLOAD = 'CMD ["$(apt-get install -y file)"]';

test("the reviewer's probe (a blank line inside a continuation) is refused", () => {
  const errors = checkDockerfile([FROM, 'RUN rm -f /x \\', '', PAYLOAD].join('\n'));
  assert.ok(errors.length > 0);
});

const HEADS = [
  ['rm', 'RUN rm -f /x \\'],
  ['openssl', 'RUN openssl version \\'],
  ['apt-get install', 'RUN apt-get install -y ocserv=${OCSERV_VERSION} \\'],
];
const GAPS = [
  ['a blank line', ['']],
  ['a spaces-only line', ['   ']],
  ['a tab-only line', ['\t']],
  ['a CRLF blank line', ['\r']],
  ['a comment then a blank line', ['# c', '']],
  ['two blank lines', ['', '']],
  ['a comment line', ['# c']],
  ['an indented comment', [' \t # x']],
  ['a bare #', ['#']],
];

for (const [head, headLine] of HEADS) {
  for (const [gap, gapLines] of GAPS) {
    test(`refused: ${gap} inside a ${head} continuation`, () => {
      const lines = [FROM, 'ARG OCSERV_VERSION=1', headLine, ...gapLines, PAYLOAD];
      const errors = checkDockerfile(lines.join('\n'));
      assert.ok(errors.some((e) => e.startsWith('line 4:') && e.includes('continuation')), errors.join('\n'));
    });
  }
}

test('a file that ends inside a continuation is refused', () => {
  const errors = checkDockerfile([FROM, 'RUN apt-get update \\'].join('\n'));
  assert.ok(errors.some((e) => e.startsWith('line 2:') && e.includes('ends inside a continuation')), errors.join('\n'));
});

test('a line ending in \\\\ continues, as in Docker (the joined \\ is refused in the path)', () => {
  const errors = checkDockerfile([FROM, 'RUN rm -f /x\\\\', '&& rm -rf /y'].join('\n'));
  assert.ok(errors.some((e) => e.startsWith('line 2:') && e.includes('rm path')), errors.join('\n'));
  assert.ok(!errors.some((e) => e.startsWith('line 3:')), errors.join('\n'));
});

// Whether Docker continues after `\` plus trailing spaces is not relied on: such a line is refused.
test('spaces or a tab after the continuation \\ are refused', () => {
  for (const tail of [' ', '\t', ' \t ']) {
    for (const next of ['  && rm -rf /var/lib/apt/lists/*', 'ADD http://x.y/z /z']) {
      const errors = checkDockerfile([FROM, `RUN openssl version \\${tail}`, next].join('\n'));
      assert.ok(
        errors.some((e) => e.startsWith('line 2:') && e.includes('after the continuation')),
        `${JSON.stringify(tail)}: ${errors.join('\n')}`,
      );
    }
  }
});

test('the real Dockerfile with CRLF line ends passes', () => {
  const text = readFileSync(join(ROOT, 'tests', 'it', 'ocserv', 'Dockerfile'), 'utf8').replaceAll('\n', '\r\n');
  assert.deepEqual(checkDockerfile(text), []);
});

// Only printable ASCII, a tab, and a CR directly before the LF: JavaScript's trim and Docker's
// whitespace rules differ outside ASCII, so no other character reaches the split.
const BYTES = [
  ['a no-break space after the continuation \\', [FROM, 'RUN openssl version \\\u00a0', 'ADD http://x.y/z /z'], 2],
  ['a vertical tab', [FROM, 'RUN apt-get update\u000b'], 2],
  ['a form feed', [FROM, '\u000cRUN apt-get update'], 2],
  ['a byte-order mark', [`\ufeff${FROM}`], 1],
  ['a non-ASCII letter in a comment', [FROM, '# caf\u00e9'], 2],
  ['a CR inside a line', [FROM, 'RUN apt-get update\r&& rm -rf /x'], 2],
  ['a NUL', [FROM, 'RUN apt-get update\u0000'], 2],
];

for (const [name, lines, lineNo] of BYTES) {
  test(`refused character: ${name}`, () => {
    const errors = checkDockerfile(lines.join('\n'));
    assert.ok(errors.some((e) => e.startsWith(`line ${lineNo}: character 0x`)), errors.join('\n'));
  });
}

// Defence in depth: each CMD string is one word of [A-Za-z0-9._/=:,+-].
for (const cmd of ['CMD ["$(x)"]', 'CMD ["`x`"]', 'CMD ["a b"]', 'CMD ["a;b"]', 'CMD [""]']) {
  test(`refused: ${cmd}`, () => {
    const lines = [...BASE];
    lines[CMD_INDEX] = cmd;
    const errors = checkDockerfile(lines.join('\n'));
    assert.ok(errors.some((e) => e.startsWith(`line ${CMD_INDEX + 1}:`)), errors.join('\n'));
  });
}
