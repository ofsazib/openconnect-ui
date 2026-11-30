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
import { checkBuildContext, checkDockerfile, fixtureErrors, logicalLines } from '../lib/dockerfile-pins.mjs';

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..', '..');
const DIGEST = `sha256:${'ab'.repeat(32)}`;
const FROM = `FROM debian@${DIGEST}`;
const CONTEXT = join(ROOT, 'tests', 'it', 'ocserv');
// A fixture file defined here (24 characters of A-Za-z0-9, built at run time; not the real one).
const TEST_PASSWORD = 'Ab3'.repeat(8);
const ENV = `IT_USER=it-user\nIT_PASSWORD=${TEST_PASSWORD}\n`;
const FILES = { 'it-user.env': ENV };
const check = (text, files = FILES) => checkDockerfile(text, files);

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

test('the real tests/it/ocserv/Dockerfile and it-user.env pass', () => {
  assert.deepEqual(checkBuildContext(CONTEXT), []);
});

test('the minimal passing file passes (the refused cases below differ in one line)', () => {
  assert.deepEqual(check(BASE.join('\n')), []);
});

test('a continuation line, a comment and a blank line pass', () => {
  const text = [FROM, '# a comment', '', 'RUN apt-get update \\', '  && rm -rf /var/lib/apt/lists/*', 'EXPOSE 443/tcp'].join('\n');
  assert.deepEqual(check(text), []);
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
    const errors = check(lines.join('\n'));
    assert.ok(errors.length > 0, `${name} passed`);
    const lineNo = index === null ? lines.length : index + 1;
    assert.ok(errors.some((e) => e.startsWith(`line ${lineNo}:`)), errors.join('\n'));
  });
}

test('an ARG declared before FROM does not count as declared', () => {
  const text = ['ARG V=1', FROM, 'RUN apt-get install -y ocserv=${V}'].join('\n');
  const errors = check(text);
  assert.ok(errors.some((e) => e.startsWith('line 1:')), errors.join('\n'));
});

test('a file without FROM is refused', () => {
  assert.ok(check('EXPOSE 443/tcp').some((e) => e.includes('FROM')));
});

// ---- the one semgrep exemption (final runs fix): `# nosemgrep: <the missing-user rule>` passes only
// on the physical line directly before CMD; every other nosemgrep comment is refused.
const NOSEMGREP = '# nosemgrep: dockerfile.security.missing-user.missing-user';
const CMD_INDEX = 6;

function withLines(edit) {
  const lines = [...BASE];
  edit(lines);
  return check(lines.join('\n'));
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
  const errors = check([FROM, 'RUN rm -f /x \\', '', PAYLOAD].join('\n'));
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
      const errors = check(lines.join('\n'));
      assert.ok(errors.some((e) => e.startsWith('line 4:') && e.includes('continuation')), errors.join('\n'));
    });
  }
}

test('a file that ends inside a continuation is refused', () => {
  const errors = check([FROM, 'RUN apt-get update \\'].join('\n'));
  assert.ok(errors.some((e) => e.startsWith('line 2:') && e.includes('ends inside a continuation')), errors.join('\n'));
});

test('a line ending in \\\\ continues, as in Docker, and is refused (no space before the final \\)', () => {
  const errors = check([FROM, 'RUN rm -f /x\\\\', '  && rm -rf /y'].join('\n'));
  assert.ok(errors.some((e) => e.startsWith('line 2:') && e.includes('directly before the continuation')), errors.join('\n'));
  assert.ok(errors.some((e) => e.startsWith('line 2:') && e.includes('rm path')), errors.join('\n'));
  assert.ok(!errors.some((e) => e.startsWith('line 3:')), errors.join('\n'));
});

// Whether Docker continues after `\` plus trailing spaces is not relied on: such a line is refused.
test('spaces or a tab after the continuation \\ are refused', () => {
  for (const tail of [' ', '\t', ' \t ']) {
    for (const next of ['  && rm -rf /var/lib/apt/lists/*', 'ADD http://x.y/z /z']) {
      const errors = check([FROM, `RUN openssl version \\${tail}`, next].join('\n'));
      assert.ok(
        errors.some((e) => e.startsWith('line 2:') && e.includes('after the continuation')),
        `${JSON.stringify(tail)}: ${errors.join('\n')}`,
      );
    }
  }
});

test('the real Dockerfile with CRLF line ends passes', () => {
  const text = readFileSync(join(CONTEXT, 'Dockerfile'), 'utf8').replaceAll('\n', '\r\n');
  assert.deepEqual(check(text, { 'it-user.env': readFileSync(join(CONTEXT, 'it-user.env'), 'utf8') }), []);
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
    const errors = check(lines.join('\n'));
    assert.ok(errors.some((e) => e.startsWith(`line ${lineNo}: character 0x`)), errors.join('\n'));
  });
}

// Defence in depth: each CMD string is one word of [A-Za-z0-9._/=:,+-].
for (const cmd of ['CMD ["$(x)"]', 'CMD ["`x`"]', 'CMD ["a b"]', 'CMD ["a;b"]', 'CMD [""]']) {
  test(`refused: ${cmd}`, () => {
    const lines = [...BASE];
    lines[CMD_INDEX] = cmd;
    const errors = check(lines.join('\n'));
    assert.ok(errors.some((e) => e.startsWith(`line ${CMD_INDEX + 1}:`)), errors.join('\n'));
  });
}

// ---- review r2 F1: the join is Docker's, and a continuation whose words depend on the join is
// refused. Docker drops the final `\` and appends the next physical line unchanged, so `a\` + `b`
// is one word `ab` to Docker. Shapes from the review log (the first was docker-proven to run
// `./tmp/it-user.env` as a program) plus one defined here.
const GLUED = [
  ['the r2 probe (`.\\` + `/tmp/it-user.env`)', 'RUN chmod 755 /tmp/it-user.env && .\\', '/tmp/it-user.env', 'RUN chmod 755 /tmp/it-user.env && ./tmp/it-user.env'],
  ['mkdir path', 'RUN mkdir -p /tmp/a\\', '/b', 'RUN mkdir -p /tmp/a/b'],
  ['rm path', 'RUN rm -f /x\\', '/y', 'RUN rm -f /x/y'],
  ['openssl option', 'RUN openssl version\\', '-a', 'RUN openssl version-a'],
  ['ARG version', 'RUN apt-get install -y ocserv=${OCSERV_VERSION}\\', 'x=1', 'RUN apt-get install -y ocserv=${OCSERV_VERSION}x=1'],
  ['apt-get flag', 'RUN apt-get install -y\\', 'o=1 ocserv=1', 'RUN apt-get install -yo=1 ocserv=1'],
  ['a chmod mode (defined here)', 'RUN chmod 75\\', '5 /x', 'RUN chmod 755 /x'],
];

for (const [name, head, next, docker] of GLUED) {
  test(`r2 F1: the join is Docker's: ${name}`, () => {
    const { lines } = logicalLines([FROM, head, next].join('\n'));
    assert.equal(lines[1].text, docker);
  });
  test(`r2 F1 refused: no space before \\ and none starting the next line: ${name}`, () => {
    const errors = check([FROM, 'ARG OCSERV_VERSION=1', head, next].join('\n'));
    assert.ok(errors.some((e) => e.startsWith('line 3:') && e.includes('directly before the continuation')), errors.join('\n'));
    assert.ok(errors.some((e) => e.startsWith('line 4:') && e.includes('must start with a space or tab')), errors.join('\n'));
  });
  test(`r2 F1 refused: no space before \\ only: ${name}`, () => {
    const errors = check([FROM, 'ARG OCSERV_VERSION=1', head, `  ${next}`].join('\n'));
    assert.ok(errors.some((e) => e.startsWith('line 3:') && e.includes('directly before the continuation')), errors.join('\n'));
  });
  test(`r2 F1 refused: no leading whitespace on the next line only: ${name}`, () => {
    const spaced = `${head.slice(0, -1)} \\`;
    const errors = check([FROM, 'ARG OCSERV_VERSION=1', spaced, next].join('\n'));
    assert.ok(errors.some((e) => e.startsWith('line 4:') && e.includes('must start with a space or tab')), errors.join('\n'));
  });
}

// What passes: a space or tab before `\` and a space or tab starting the next line. The join
// (Docker's) and a join that adds a space give the same words.
const words = (t) => t.split(/[ \t]+/).filter(Boolean);
for (const [before, lead] of [[' ', ' '], [' ', '\t'], ['\t', '    '], ['  ', '\t ']]) {
  test(`a continuation with ${JSON.stringify(before)} before \\ and ${JSON.stringify(lead)} leading passes; both joins give the same words`, () => {
    const head = `RUN apt-get update${before}\\`;
    const next = `${lead}&& rm -rf /var/lib/apt/lists/*`;
    assert.deepEqual(check([FROM, head, next].join('\n')), []);
    const { lines } = logicalLines([FROM, head, next].join('\n'));
    assert.equal(lines[1].text, `RUN apt-get update${before}${next}`);
    assert.deepEqual(words(lines[1].text), words(`${head.slice(0, -1).trim()} ${next.trim()}`));
  });
}

// ---- review r2 N1: the sourced it-user.env is checked by fixture::parse's rule, and only
// `COPY it-user.env /tmp/it-user.env` writes that path (or a directory above it).
const SOURCE_INDEX = 4;

test('r2 N1: BASE without it-user.env given is refused on the sourcing RUN', () => {
  const errors = check(BASE.join('\n'), {});
  assert.ok(errors.some((e) => e.startsWith(`line ${SOURCE_INDEX + 1}:`) && e.includes('not given')), errors.join('\n'));
});

const BAD_ENV = [
  ['a command line', `IT_USER=it-user\nIT_PASSWORD=${TEST_PASSWORD}\napt-get install -y file\n`, 3],
  ['a command after an assignment', `IT_USER=it-user && touch /x\nIT_PASSWORD=${TEST_PASSWORD}\n`, 1],
  ['an assignment with a command substitution', `IT_USER=$(id)\nIT_PASSWORD=${TEST_PASSWORD}\n`, 1],
  ['another variable', `IT_USER=it-user\nIT_PASSWORD=${TEST_PASSWORD}\nPATH=/x\n`, 3],
  ['a blank line', `IT_USER=it-user\n\nIT_PASSWORD=${TEST_PASSWORD}\n`, 2],
  ['a comment', `# c\nIT_USER=it-user\nIT_PASSWORD=${TEST_PASSWORD}\n`, 1],
  ['a CRLF line end', `IT_USER=it-user\r\nIT_PASSWORD=${TEST_PASSWORD}\n`, 1],
  ['a short password', `IT_USER=it-user\nIT_PASSWORD=${TEST_PASSWORD.slice(1)}\n`, 2],
  ['a password with a space', `IT_USER=it-user\nIT_PASSWORD=${TEST_PASSWORD.slice(1)} \n`, 2],
  ['another user', `IT_USER=root\nIT_PASSWORD=${TEST_PASSWORD}\n`, 1],
  ['a key twice', `IT_USER=it-user\nIT_USER=it-user\nIT_PASSWORD=${TEST_PASSWORD}\n`, 2],
];

for (const [name, env, envLine] of BAD_ENV) {
  test(`r2 N1 refused: it-user.env with ${name}`, () => {
    const envErrors = fixtureErrors(env);
    assert.ok(envErrors.some((e) => e.startsWith(`it-user.env line ${envLine}:`)), envErrors.join('\n'));
    assert.ok(envErrors.every((e) => !e.includes(TEST_PASSWORD.slice(1))), 'a refusal quotes the password');
    const errors = check(BASE.join('\n'), { 'it-user.env': env });
    assert.ok(errors.some((e) => e.startsWith(`line ${SOURCE_INDEX + 1}: sourced it-user.env line ${envLine}:`)), errors.join('\n'));
  });
}

for (const [name, env, key] of [
  ['no IT_PASSWORD', 'IT_USER=it-user\n', 'IT_PASSWORD'],
  ['no IT_USER', `IT_PASSWORD=${TEST_PASSWORD}`, 'IT_USER'],
  ['an empty file', '', 'IT_USER'],
]) {
  test(`r2 N1 refused: it-user.env with ${name}`, () => {
    assert.ok(fixtureErrors(env).includes(`it-user.env: ${key} missing`), fixtureErrors(env).join('\n'));
  });
}

test('r2 N1: the real it-user.env passes the fixture rule; either line order and no final LF pass', () => {
  assert.deepEqual(fixtureErrors(readFileSync(join(CONTEXT, 'it-user.env'), 'utf8')), []);
  assert.deepEqual(fixtureErrors(`IT_PASSWORD=${TEST_PASSWORD}\nIT_USER=it-user`), []);
});

// [name, edit of BASE, refused line (1-based in the edited file)]
const ENV_WRITERS = [
  ['another COPY source to the path', (l) => l.splice(3, 1, 'COPY other.sh /tmp/it-user.env'), 4],
  ['a COPY to /tmp', (l) => l.splice(3, 0, 'COPY tmpdir /tmp'), 4],
  ['a COPY to /tmp/', (l) => l.splice(3, 0, 'COPY tmpdir /tmp/'), 4],
  ['a COPY to /', (l) => l.splice(3, 0, 'COPY tree /'), 4],
  ['a COPY to //tmp/./it-user.env', (l) => l.splice(3, 0, 'COPY it-user.env //tmp/./it-user.env'), 4],
  ['a COPY into /tmp/it-user.env/', (l) => l.splice(3, 0, 'COPY it-user.env /tmp/it-user.env/'), 4],
  ['a RUN between the COPY and the sourcing', (l) => l.splice(4, 0, 'RUN mkdir -p /x'), 6],
  ['the sourcing not first in its RUN', (l) => l.splice(4, 1, `RUN mkdir -p /x && ${l[4].slice(4)}`), 5],
  ['a sourcing RUN without the COPY', (l) => l.splice(3, 1), 4],
  ['a second sourcing RUN', (l) => l.push('RUN . /tmp/it-user.env'), 8],
  ['openssl writing the path', (l) => l.splice(3, 0, 'RUN openssl rand -out /tmp/it-user.env 8'), 4],
  ['openssl writing the path by a relative word', (l) => l.splice(3, 0, 'RUN openssl rand -out tmp/../tmp/it-user.env 8'), 4],
  ['mkdir of the path', (l) => l.splice(3, 0, 'RUN mkdir -p /tmp/it-user.env'), 4],
  ['chmod of the path', (l) => l.splice(5, 0, 'RUN chmod 755 /tmp/it-user.env'), 6],
  ['a glob in chmod', (l) => l.splice(3, 0, 'RUN chmod 755 /tmp/it-user.e*'), 4],
];

for (const [name, edit, lineNo] of ENV_WRITERS) {
  test(`r2 N1 refused: ${name}`, () => {
    const errors = withLines(edit);
    assert.ok(errors.some((e) => e.startsWith(`line ${lineNo}:`)), errors.join('\n'));
  });
}

// The keyword split always matches: a logical line that starts with whitespace Docker's
// left-trim does not remove (here a form feed, defined here) is refused as an instruction too.
test('a line starting with a form feed is refused as an instruction, not a TypeError', () => {
  const errors = check([FROM, '\u000cRUN apt-get update'].join('\n'));
  assert.ok(errors.includes('line 2: instruction  refused'), errors.join('\n'));
});
