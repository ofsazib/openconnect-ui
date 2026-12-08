// Task 047 AC 1 and AC 4: the licence, the workspace packages' licence field (cargo metadata) and
// the community files (code of conduct, contributing guide, security policy, issue and PR templates).
// Run: node --test 'scripts/tests/*.test.mjs' (scripts/app-test.sh runs it in `make test`).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { dirname, join } from 'node:path';
import { lstatSync, readFileSync } from 'node:fs';

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..', '..');
const read = (p) => readFileSync(join(ROOT, p), 'utf8');
const ADVISORIES = 'https://github.com/ofsazib/openconnect-ui/security/advisories/new';
const PARSE =
  'require "yaml"; require "json"; ' +
  'print JSON.generate(YAML.safe_load(File.read(ARGV[0]), permitted_classes: [], permitted_symbols: [], aliases: false))';
const yaml = (p) => JSON.parse(execFileSync('/usr/bin/ruby', ['-e', PARSE, join(ROOT, p)], { encoding: 'utf8' }));

/** The names of the packages in `meta` (cargo metadata JSON) whose licence is not exactly `MIT`. */
export function nonMit(meta) {
  return meta.packages.filter((p) => p.license !== 'MIT').map((p) => p.name);
}

function metadata(manifest) {
  const args = ['metadata', '--no-deps', '--format-version', '1', '--locked', '--offline'];
  if (manifest) args.push('--manifest-path', join(ROOT, manifest));
  return JSON.parse(execFileSync('cargo', args, { cwd: ROOT, encoding: 'utf8', maxBuffer: 64 << 20 }));
}

test('LICENSE is the MIT licence with the 2026 copyright', () => {
  const lines = read('LICENSE').split('\n');
  assert.equal(lines[0], 'MIT License');
  assert.equal(lines[2], 'Copyright (c) 2026 Omar Faruk Sazib');
  const text = lines.join(' ');
  assert.ok(text.includes('Permission is hereby granted, free of charge, to any person obtaining a copy'));
  assert.ok(text.includes('THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND'));
});

test('every workspace package is MIT (cargo metadata)', () => {
  const main = metadata();
  assert.deepEqual(main.packages.map((p) => p.name).sort(), ['agent', 'cli', 'helper', 'ocui-core', 'ocui-test-support']);
  assert.deepEqual(nonMit(main), []);
  const it = metadata('crates/it/Cargo.toml');
  assert.deepEqual(it.packages.map((p) => p.name), ['ocui-it']);
  assert.deepEqual(nonMit(it), []);
});

test('nonMit flags a package that is not MIT', () => {
  const meta = { packages: [{ name: 'a', license: 'MIT' }, { name: 'b', license: 'Apache-2.0' }, { name: 'c', license: null }, { name: 'd', license: 'MIT OR Apache-2.0' }] };
  assert.deepEqual(nonMit(meta), ['b', 'c', 'd']);
});

const COMMUNITY = [
  'LICENSE',
  'CODE_OF_CONDUCT.md',
  'CONTRIBUTING.md',
  'SECURITY.md',
  'THIRD_PARTY_NOTICES.md',
  '.github/pull_request_template.md',
  '.github/ISSUE_TEMPLATE/bug_report.yml',
  '.github/ISSUE_TEMPLATE/feature_request.yml',
  '.github/ISSUE_TEMPLATE/config.yml',
];
for (const p of COMMUNITY) {
  test(`community file exists: ${p}`, () => {
    const st = lstatSync(join(ROOT, p));
    assert.ok(st.isFile(), `${p} is not a regular file`);
    assert.ok(st.size > 0, `${p} is empty`);
  });
}

/** Text that looks like an email address (`x@host.tld`). */
const EMAIL = /[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}/;

test('code of conduct is Contributor Covenant 2.1 with the private-report contact', () => {
  const t = read('CODE_OF_CONDUCT.md');
  assert.ok(t.includes('Contributor Covenant'));
  assert.ok(t.includes('version 2.1'));
  assert.ok(t.includes(ADVISORIES));
  assert.equal(EMAIL.exec(t), null);
});

test('security policy names private vulnerability reporting, the supported version, timeline and scope', () => {
  const t = read('SECURITY.md');
  for (const s of [ADVISORIES, 'Supported versions', 'latest release', '7 days', '14 days', '90 days', 'Helper', 'Keychain', 'IPC']) {
    assert.ok(t.includes(s), `SECURITY.md lacks ${s}`);
  }
  assert.equal(EMAIL.exec(t), null);
});

test('contributing names the flow, commits, gate, task docs, invariants and coverage limits', () => {
  const t = read('CONTRIBUTING.md');
  for (const s of [
    'task/<id>-<slug>', '`dev`', '`main`', 'Conventional Commits', 'make check', 'docs/03-backlog/tasks/',
    '](AGENTS.md)', '](docs/01-technical-specs/07-coding-standards/general.md)',
    '](docs/01-technical-specs/07-coding-standards/app.md)', 'lower bound', '`platform/`', '`make it`',
    'OCUI_WRITE_SCREENSHOTS=1', 'node scripts/third-party-notices.mjs', 'Global Upload Token',
  ]) {
    assert.ok(t.includes(s), `CONTRIBUTING.md lacks ${s}`);
  }
});

test('issue templates parse and config links the security policy', () => {
  for (const p of ['.github/ISSUE_TEMPLATE/bug_report.yml', '.github/ISSUE_TEMPLATE/feature_request.yml']) {
    const f = yaml(p);
    assert.equal(typeof f.name, 'string', p);
    assert.equal(typeof f.description, 'string', p);
    assert.ok(Array.isArray(f.body) && f.body.length > 0, p);
  }
  const bug = read('.github/ISSUE_TEMPLATE/bug_report.yml');
  assert.ok(bug.includes('vpn.example.com'), 'the bug form tells reporters to replace server hosts');
  assert.ok(bug.includes('replace'), 'the bug form has the redaction note');
  const cfg = yaml('.github/ISSUE_TEMPLATE/config.yml');
  assert.equal(cfg.blank_issues_enabled, false);
  assert.ok(cfg.contact_links.some((l) => l.url === ADVISORIES));
});

test('PR template asks for the task id, tests and make check', () => {
  const t = read('.github/pull_request_template.md');
  assert.ok(t.includes('Task:'));
  assert.ok(t.includes('- [ ] `make check`'));
  assert.ok(t.includes('- [ ] Tests'));
});
