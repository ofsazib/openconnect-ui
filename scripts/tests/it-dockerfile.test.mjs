// The make it image pins (task 016, plan G6): tests/it/ocserv/Dockerfile's base is pinned by
// digest, each apt package by a literal version, and nothing else pulls an image. The check is
// scripts/lib/dockerfile-pins.mjs (a parse by the Dockerfile grammar with closed allow-lists);
// every refused shape below is defined here, so no detector can know it in advance.
// Run: node --test 'scripts/tests/*.test.mjs' (scripts/app-test.sh runs it in `make test`).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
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
