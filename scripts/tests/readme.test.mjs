// Task 047 AC 2 and AC 3: the README's head (title, pitch, badges, screenshots), its sections in
// order and what each holds, and the link targets of the project's top-level docs.
// Link check (plan F3): outside fenced code and inline code spans, the scanner collects targets of
// a closed list of constructs C: inline `](t)`, `](t "title")` (title dropped), `](<t>)`,
// reference definitions `[label]: t` at a line start, HTML `<img src="t">` and `<a href="t">`.
// Each target is one kind of the closed list K: `https://…` and `#…` are skipped; a relative
// path (no scheme, not starting with `/`) must resolve, relative to its file, to a path inside
// the repo; any other target (`http:`, `mailto:`, `ftp:`, `//host`, `/abs`, another scheme, empty)
// is refused. A `](`, `<img`, `<a ` or `]:` it cannot parse into one of C is refused.
// Run: node --test 'scripts/tests/*.test.mjs' (scripts/app-test.sh runs it in `make test`).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { fileURLToPath } from 'node:url';
import { dirname, join, relative, resolve, sep } from 'node:path';
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..', '..');
const README = readFileSync(join(ROOT, 'README.md'), 'utf8');

/** `text` with fenced code blocks and inline code spans blanked (line count kept). */
function prose(text) {
  let fence = null;
  return text
    .split('\n')
    .map((line) => {
      const m = /^\s{0,3}(`{3,}|~{3,})/.exec(line);
      if (fence) {
        if (m && m[1][0] === fence[0] && m[1].length >= fence.length) fence = null;
        return '';
      }
      if (m) {
        fence = m[1];
        return '';
      }
      return line.replace(/(`+)[^`]*?\1/g, (s) => ' '.repeat(s.length));
    })
    .join('\n');
}

/**
 * Every link target in `text`: [{line, target}] and the problems of constructs it could not
 * parse: [{line, what}].
 */
export function scanLinks(text) {
  const targets = [];
  const problems = [];
  prose(text)
    .split('\n')
    .forEach((line, i) => {
      const n = i + 1;
      const def = /^\s{0,3}\[[^\]]+\]:(.*)$/.exec(line);
      if (def) {
        const m = /^\s+(<[^>]*>|\S+)(\s+"[^"]*")?\s*$/.exec(def[1]);
        if (m) targets.push({ line: n, target: m[1].replace(/^<(.*)>$/, '$1') });
        else problems.push({ line: n, what: 'unparsed link construct' });
      } else if (line.includes(']:')) {
        problems.push({ line: n, what: 'unparsed link construct' });
      }
      // Inline links first; their parsed spans are blanked so an angle-bracket target such as
      // `](<a b.md>)` is not read again as an HTML tag.
      let masked = line;
      let at = 0;
      while ((at = line.indexOf('](', at)) >= 0) {
        const rest = line.slice(at + 2);
        const m = /^(?:<([^>]*)>|([^\s)]*))(?:\s+"[^"]*")?\)/.exec(rest);
        if (m) {
          targets.push({ line: n, target: m[1] ?? m[2] });
          masked = masked.slice(0, at) + ' '.repeat(m[0].length + 2) + masked.slice(at + 2 + m[0].length);
        } else problems.push({ line: n, what: 'unparsed link construct' });
        at += 2;
      }
      for (const [tag, attr] of [['<img', 'src'], ['<a ', 'href']]) {
        let p = 0;
        while ((p = masked.indexOf(tag, p)) >= 0) {
          const end = masked.indexOf('>', p);
          const body = end < 0 ? '' : masked.slice(p, end);
          const m = new RegExp(`\\s${attr}="([^"]*)"`).exec(body);
          if (m) targets.push({ line: n, target: m[1] });
          else problems.push({ line: n, what: 'unparsed link construct' });
          p += tag.length;
        }
      }
    });
  return { targets, problems };
}

/** The kind of `target` (closed list K): 'skip', 'path' or 'refused'. */
export function kindOf(target) {
  if (target.startsWith('https://') || target.startsWith('#')) return 'skip';
  if (target === '' || target.startsWith('/') || /^[A-Za-z][A-Za-z0-9+.-]*:/.test(target)) return 'refused';
  return 'path';
}

/** The problems of the links in `file` (its text `text`, resolved against `root`). */
export function linkProblems(file, text, root = ROOT) {
  const { targets, problems } = scanLinks(text);
  const out = problems.map((p) => `${file}:${p.line}: ${p.what}`);
  for (const { line, target } of targets) {
    const kind = kindOf(target);
    if (kind === 'refused') out.push(`${file}:${line}: ${target}: link kind not allowed`);
    if (kind !== 'path') continue;
    let path;
    try {
      path = decodeURIComponent(target.split(/[#?]/)[0]);
    } catch {
      out.push(`${file}:${line}: ${target}: not a valid path`);
      continue;
    }
    const abs = resolve(root, dirname(file), path);
    const rel = relative(root, abs);
    if (rel.startsWith('..') || rel.startsWith(sep)) out.push(`${file}:${line}: ${target}: outside the repo`);
    else if (!existsSync(abs)) out.push(`${file}:${line}: ${target}: missing`);
  }
  return out;
}

const DOCS = ['README.md', 'CONTRIBUTING.md', 'CODE_OF_CONDUCT.md', 'SECURITY.md', 'THIRD_PARTY_NOTICES.md', 'docs/user-guide.md'];
for (const file of DOCS) {
  test(`every link target in ${file} is of a listed kind and resolves`, () => {
    assert.deepEqual(linkProblems(file, readFileSync(join(ROOT, file), 'utf8')), []);
  });
}

// [name, text, expected problems (the part after `f.md:1: `)] in a temp root holding `a b.md`.
const LINK_KINDS = [
  ['reference definition to a missing file', '[x]: docs/missing.md', ['docs/missing.md: missing']],
  ['img src to a missing file', '<img src="docs/assets/nope.png" alt="x">', ['docs/assets/nope.png: missing']],
  ['a href to a missing file', '<a href="docs/nope.md">x</a>', ['docs/nope.md: missing']],
  ['inline with a title resolves', '[x](f.md "t")', []],
  ['angle-bracket target with a space resolves', '[x](<a b.md>)', []],
  ['percent-encoded path resolves', '[x](a%20b.md#top)', []],
  ['ftp refused', '[x](ftp://x)', ['ftp://x: link kind not allowed']],
  ['protocol-relative refused', '[x](//host/x)', ['//host/x: link kind not allowed']],
  ['absolute path refused', '[x](/etc/hosts)', ['/etc/hosts: link kind not allowed']],
  ['http refused', '[x](http://x)', ['http://x: link kind not allowed']],
  ['mailto refused', '[x](mailto:a)', ['mailto:a: link kind not allowed']],
  ['empty target refused', '[x]()', [': link kind not allowed']],
  ['https skipped', '[x](https://x)', []],
  ['fragment skipped', '[x](#a)', []],
  ['parent directory refused', '[x](../outside.md)', ['../outside.md: outside the repo']],
  ['a without href unparsed', '<a name="x">', ['unparsed link construct']],
  ['unclosed inline link unparsed', '[x](f.md', ['unparsed link construct']],
  ['a test-defined construct: ]: mid-line', 'see [x]: y', ['unparsed link construct']],
  ['links in code are not links', '`[x](missing.md)`\n```\n[y](missing.md)\n```', []],
];
for (const [name, text, want] of LINK_KINDS) {
  test(`link kind: ${name}`, () => {
    const root = mkdtempSync(join(tmpdir(), 'ocui-links-'));
    try {
      writeFileSync(join(root, 'a b.md'), 'x');
      writeFileSync(join(root, 'f.md'), text);
      assert.deepEqual(linkProblems('f.md', text, root), want.map((w) => `f.md:1: ${w}`));
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  });
}

const SECTIONS = ['Features', 'Install', 'Usage', 'Uninstall', 'Build from source', 'Architecture', 'Security model', 'Contributing', 'License'];

/** The `## ` headings outside fenced code, in order. */
const h2s = (text) => prose(text).split('\n').filter((l) => l.startsWith('## ')).map((l) => l.slice(3));

test("README h2 sections are exactly §2's list, in order", () => {
  assert.deepEqual(h2s(README), SECTIONS);
});

test("today's h2 list is refused (red side)", () => {
  assert.notDeepEqual(h2s('# t\n\n## Install with Homebrew\n\n## Host needs\n'), SECTIONS);
});

const REPO = 'https://github.com/ofsazib/openconnect-ui';
/** [alt, image, link]: the closed badge list, in order. */
const BADGES = [
  ['CI', 'https://img.shields.io/github/actions/workflow/status/ofsazib/openconnect-ui/check.yml?branch=dev&label=CI', `${REPO}/actions/workflows/check.yml`],
  ['Latest release', 'https://img.shields.io/github/v/release/ofsazib/openconnect-ui', `${REPO}/releases/latest`],
  ['Downloads', 'https://img.shields.io/github/downloads/ofsazib/openconnect-ui/total', `${REPO}/releases`],
  ['Homebrew tap', 'https://img.shields.io/github/v/release/ofsazib/openconnect-ui?label=homebrew%20tap', 'https://github.com/ofsazib/homebrew-tap'],
  ['License: MIT', 'https://img.shields.io/badge/license-MIT-blue', 'LICENSE'],
  ['Platform: macOS 13+', 'https://img.shields.io/badge/macOS-13%2B-lightgrey', `${REPO}#install`],
  ['Rust MSRV', 'https://img.shields.io/badge/dynamic/toml?url=https://raw.githubusercontent.com/ofsazib/openconnect-ui/main/Cargo.toml&query=%24.workspace.package%5B%27rust-version%27%5D&label=rust', 'rust-toolchain.toml'],
  ['Coverage', 'https://img.shields.io/codecov/c/github/ofsazib/openconnect-ui/dev', 'https://codecov.io/gh/ofsazib/openconnect-ui'],
  ['PRs welcome', 'https://img.shields.io/badge/PRs-welcome-brightgreen', 'CONTRIBUTING.md'],
];
const BADGE = /^\[!\[([^\]]+)\]\(([^)\s]+)\)\]\(([^)\s]+)\)$/;

/** The README's head: [title, pitch lines, badge lines, screenshot lines] (blocks split by blank lines). */
function head(text) {
  const before = text.split('\n## ')[0];
  const blocks = before.split(/\n\s*\n/).map((b) => b.split('\n').filter((l) => l.trim() !== '' && !l.startsWith('<!--')));
  return blocks.filter((b) => b.length > 0);
}

/** The problems of a badge block: each line must parse, equal BADGES in order and name this repo, its tap or a repo file. */
export function badgeProblems(lines, root = ROOT) {
  const out = [];
  const got = lines.map((l) => BADGE.exec(l));
  got.forEach((m, i) => {
    if (!m) return out.push(`line ${i}: not a badge`);
    const [, , image, link] = m;
    const names = (s) => s.includes('ofsazib/openconnect-ui') || s.includes('ofsazib/homebrew-tap');
    const repoFile = kindOf(link) === 'path' && existsSync(join(root, link));
    if (!names(image) && !names(link) && !repoFile) out.push(`line ${i}: ${image} names neither this repo nor its tap`);
  });
  const want = BADGES.map(([alt, image, link]) => `[![${alt}](${image})](${link})`);
  if (JSON.stringify(lines) !== JSON.stringify(want)) out.push('the badges differ from BADGES');
  return out;
}

test('README opens with the title, one pitch line, the badge block, then the screenshots', () => {
  const b = head(README);
  assert.equal(b.length, 4, JSON.stringify(b));
  assert.deepEqual(b[0], ['# OpenConnect UI']);
  assert.equal(b[1].length, 1);
  assert.ok(b[2].every((l) => BADGE.test(l)));
  const images = b[3].join('\n').match(/docs\/assets\/[a-z-]+\.png/g);
  assert.deepEqual(images, ['docs/assets/popover-dark.png', 'docs/assets/settings-dark.png', 'docs/assets/popover-light.png', 'docs/assets/settings-light.png']);
});

test('badges are exactly BADGES, in order, each naming this repo or its tap', () => {
  assert.deepEqual(badgeProblems(head(README)[2]), []);
});

test('badge red side: an extra badge or one pointing to another repo is refused', () => {
  const good = BADGES.map(([alt, image, link]) => `[![${alt}](${image})](${link})`);
  assert.ok(badgeProblems([...good, '[![x](https://img.shields.io/badge/x-y-z)](https://example.com/other/repo)']).length > 0);
  const other = ['[![x](https://img.shields.io/github/v/release/other/repo)](https://github.com/other/repo)'];
  assert.ok(badgeProblems(other).some((p) => p.includes('names neither')));
  assert.ok(badgeProblems(['not a badge']).some((p) => p.includes('not a badge')));
});

/** The text of each h2 section, by name. */
function sections(text) {
  const out = {};
  const lines = text.split('\n');
  const p = prose(text).split('\n');
  let cur = null;
  lines.forEach((l, i) => {
    if (p[i].startsWith('## ')) {
      cur = p[i].slice(3);
      out[cur] = [];
    } else if (cur) out[cur].push(l);
  });
  // Each body is the exact text between its heading line and the next (a substring of `text`).
  for (const k of Object.keys(out)) out[k] = out[k].join('\n');
  return out;
}

// [section, kind ('text' | 'textI' (case-insensitive) | 'link'), value].
const SECTION_CONTENT = [
  ['Install', 'text', 'brew install --cask ofsazib/tap/openconnect-ui'],
  ['Install', 'textI', 'first launch'],
  ['Install', 'text', 'Gatekeeper'],
  ['Install', 'link', 'docs/01-technical-specs/01-architecture/decisions/0013-ad-hoc-signing-and-homebrew-tap.md'],
  ['Install', 'link', 'CHANGELOG.md'],
  ['Install', 'link', 'docs/user-guide.md'],
  ['Usage', 'textI', 'menu bar'],
  ['Usage', 'text', 'Profile'],
  ['Usage', 'text', 'ocui status'],
  ['Usage', 'text', 'ocui connect'],
  ['Uninstall', 'text', 'brew uninstall --cask openconnect-ui'],
  ['Uninstall', 'text', '--zap'],
  ['Uninstall', 'text', 'Uninstall OpenConnect UI…'],
  ['Build from source', 'text', 'make host-tools'],
  ['Build from source', 'text', 'make check'],
  ['Build from source', 'text', 'make bundle'],
  ['Architecture', 'text', 'Agent'],
  ['Architecture', 'text', 'Helper'],
  ['Architecture', 'link', 'docs/01-technical-specs/'],
  ['Security model', 'text', 'Keychain'],
  ['Security model', 'text', 'stdin'],
  ['Security model', 'text', 'Helper'],
  ['Security model', 'link', 'AGENTS.md'],
  ['Security model', 'link', 'SECURITY.md'],
  ['Contributing', 'link', 'CONTRIBUTING.md'],
  ['Contributing', 'link', 'CODE_OF_CONDUCT.md'],
  ['License', 'text', 'MIT'],
  ['License', 'link', 'LICENSE'],
  ['License', 'link', 'THIRD_PARTY_NOTICES.md'],
];

/** The SECTION_CONTENT items `text` lacks, as `section: value`. */
function missingContent(text) {
  const s = sections(text);
  return SECTION_CONTENT.filter(([sec, kind, v]) => {
    const body = s[sec] ?? '';
    if (kind === 'text') return !body.includes(v);
    if (kind === 'textI') return !body.toLowerCase().includes(v.toLowerCase());
    return !scanLinks(body).targets.some((t) => t.target === v);
  }).map(([sec, , v]) => `${sec}: ${v}`);
}

test('each section holds what §2 lists', () => {
  assert.deepEqual(missingContent(README), []);
});

/** The README with SECTION_CONTENT item `i` removed from its section. */
function without(i) {
  const [sec, kind, v] = SECTION_CONTENT[i];
  const s = sections(README);
  const body = s[sec];
  let cut;
  if (kind === 'link') cut = body.split(`](${v})`).join('](#removed)').split(`[${v}]`).join('[removed]');
  else if (kind === 'textI') cut = body.replace(new RegExp(v.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'), 'gi'), '');
  else cut = body.split(v).join('');
  return README.replace(body, cut);
}
SECTION_CONTENT.forEach(([sec, , v], i) => {
  test(`section content red side: ${sec} without ${v} is reported`, () => {
    assert.ok(missingContent(without(i)).includes(`${sec}: ${v}`));
  });
});
