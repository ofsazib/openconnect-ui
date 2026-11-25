#!/usr/bin/env node
// The claims list: prints `file:line: text` for each added prose line that holds one of the
// listed words (WORDS) within that line, so a two-word term split by a line wrap is not listed.
// A list for a person to clear, not a gate: it exits 0 whatever it lists, and 2 when git cannot
// run, BASE has no merge base with HEAD, or BASE is not given and .claude/project.json is missing.
//
// usage: node scripts/claims-scan.mjs [BASE] [-- PATH...]
//   BASE   default origin/<vcs.base> from .claude/project.json; the diff is the working tree
//          against merge-base(BASE, HEAD), plus untracked files (not ignored ones)
//   PATH   limit to these git pathspecs, relative to the checkout root (default: the whole checkout)
// Prints the list on stdout and `claims-scan: <n> line(s) to clear` on stderr.
// Zero dependencies; Node >= 20; runs on the host.
import { readFileSync, statSync } from 'node:fs';
import { basename, extname, join } from 'node:path';
import { execFileSync } from 'node:child_process';
import { pathToFileURL } from 'node:url';
import { loadProject, repoRoot } from './lib/project.mjs';

// The listed terms, any letter case, each matched within one line of prose.
// Stems: never, always, guarantee, identical and impossib match with a run of ASCII letters after
// them (nevermore, guaranteeing, identically, impossibility). Whole words: every, only, any, all;
// cannot, can not, can't (either apostrophe); append-only; fail plus a run of ASCII letters, then
// a space or `-`, then closed. A letter, digit, `_` or `-` right before or after a term makes it
// part of another word (`all_items`, `never_retry`, `read-only`, `always-on`, `everything`).
const W = String.raw`[\p{L}\p{N}\p{M}_\-]`;
export const WORDS = new RegExp(
  String.raw`(?<!${W})(?:` +
    String.raw`(?:never|always|guarantee|identical|impossib)[a-z]*|` +
    String.raw`every|only|any|all|` +
    String.raw`cannot|can\s+not|can['’]t|` +
    String.raw`fail[a-z]*(?:\s+|-)closed|` +
    String.raw`append-only)(?!${W})`,
  'iu',
);

// ---------------------------------------------------------------------------------------------
// PER-PACK FACTS: which files hold prose, and which reader finds it. Add a row when a pack
// brings a new file type; a file matching no row is not scanned.
//   python   `#` comments and docstrings (the leading string of a module, class or function)
//   markdown lines outside fenced, indented and HTML blocks, with inline code spans removed
//   js       `//` and `/* */` comments (quoted strings and template literals skipped)
//   hcl      `#`, `//` and `/* */` comments (double-quoted strings skipped)
//   hash     lines whose first non-blank character is `#` (not a `#!` first line)
const PROSE_BY_EXT = {
  '.py': 'python', // python-fastapi
  '.md': 'markdown', // every project
  '.ts': 'js', '.tsx': 'js', '.js': 'js', '.jsx': 'js', '.mjs': 'js', '.cjs': 'js', // react-vite, keel scripts
  '.tf': 'hcl', '.tfvars': 'hcl', '.hcl': 'hcl', // terraform-aws (.tftest.hcl ends in .hcl)
  '.sh': 'hash', '.bash': 'hash', '.mk': 'hash', '.yml': 'hash', '.yaml': 'hash', '.toml': 'hash', // any
};
const PROSE_BY_NAME = { Makefile: 'hash', Dockerfile: 'hash', '.env.example': 'hash' };
const PROSE_BY_PREFIX = { 'Dockerfile.': 'hash' };
// ---------------------------------------------------------------------------------------------

const splitLines = (text) => {
  const lines = text.split(/\r\n|\n|\r/);
  if (lines.length && lines[lines.length - 1] === '') lines.pop();
  return lines;
};
const lineAt = (source, i) => {
  let n = 1;
  for (let k = source.indexOf('\n'); k !== -1 && k < i; k = source.indexOf('\n', k + 1)) n++;
  return n;
};

/** Line numbers (in the new file) of each `+` line, per file. */
export function addedLines(diff) {
  const found = {};
  let path = null;
  let line = 0;
  for (const row of diff.split('\n')) {
    if (row.startsWith('+++ ')) {
      const target = row.slice(4).split('\t', 1)[0];
      path = target.startsWith('b/') ? target.slice(2) : null;
      continue;
    }
    if (row.startsWith('@@')) {
      const m = /^@@ -\d+(?:,\d+)? \+(\d+)(?:,\d+)? @@/.exec(row);
      line = m ? Number(m[1]) : 0;
      continue;
    }
    if (path === null || row.startsWith('--- ') || row.startsWith('\\')) continue;
    if (row.startsWith('+')) {
      (found[path] ??= []).push(line);
      line += 1;
    } else if (row.startsWith(' ')) {
      line += 1;
    }
  }
  return found;
}

/** Index after the quoted literal opened at `i`; a newline ends a one-line literal. */
function skipQuoted(source, i, quote, multiline) {
  i += 1;
  while (i < source.length) {
    const c = source[i];
    if (c === '\\') { i += 2; continue; }
    if (c === quote || (c === '\n' && !multiline)) return i + 1;
    i += 1;
  }
  return i;
}

/** Comments of a C-like source: `//` and `/* *\/` (plus `#` when `hash`), strings skipped. */
function cLikeProse(source, { quotes, hash }) {
  const prose = new Map();
  let i = 0;
  while (i < source.length) {
    let end;
    let parts;
    if (source.startsWith('//', i) || (hash && source[i] === '#')) {
      const skip = source[i] === '#' ? 1 : 2;
      end = source.indexOf('\n', i);
      if (end < 0) end = source.length;
      parts = [source.slice(i + skip, end)];
    } else if (source.startsWith('/*', i)) {
      end = source.indexOf('*/', i + 2);
      end = end < 0 ? source.length : end + 2;
      parts = source.slice(i + 2, end - 2).split('\n');
    } else if (quotes.includes(source[i])) {
      i = skipQuoted(source, i, source[i], source[i] === '`');
      continue;
    } else {
      i += 1;
      continue;
    }
    const first = lineAt(source, i);
    parts.forEach((part, k) => {
      const list = prose.get(first + k) ?? [];
      list.push(part.replace(/^[ *]+|[ *]+$/g, ''));
      prose.set(first + k, list);
    });
    i = end;
  }
  return new Map([...prose].map(([n, list]) => [n, list.join(' ').trim()]));
}

export const jsProse = (source) => cLikeProse(source, { quotes: '\'"`', hash: false });
export const hclProse = (source) => cLikeProse(source, { quotes: '"', hash: true });

export function hashProse(source) {
  const prose = new Map();
  splitLines(source).forEach((line, k) => {
    const text = line.trim();
    if (text.startsWith('#') && !(k === 0 && text.startsWith('#!'))) prose.set(k + 1, text.replace(/^#+/, '').trim());
  });
  return prose;
}

/**
 * `#` comments, and docstrings: a string literal that opens the first statement of the module
 * or of a body whose header (the logical line before it) is a `def`, `async def` or `class`
 * ending in `:`. Every line a docstring spans is prose, as written.
 */
export function pythonProse(source) {
  const comments = new Map();
  const docLines = new Set();
  let depth = 0;
  let logical = ''; // code of the current logical line, strings as `S`
  let previous = null; // code of the last logical line that had code
  let i = 0;
  const endLogical = () => {
    if (logical.trim()) previous = logical;
    logical = '';
  };
  while (i < source.length) {
    const c = source[i];
    if (c === '#') {
      let end = source.indexOf('\n', i);
      if (end < 0) end = source.length;
      comments.set(lineAt(source, i), source.slice(i, end).replace(/^#+/, '').trim());
      i = end;
      continue;
    }
    if (c === '\\' && source[i + 1] === '\n') { i += 2; continue; }
    if (c === '\n') {
      if (depth === 0) endLogical();
      i += 1;
      continue;
    }
    if (c === '"' || c === "'") {
      const triple = source.startsWith(c.repeat(3), i);
      let end;
      if (triple) {
        end = i + 3;
        while (end < source.length && !source.startsWith(c.repeat(3), end)) end += source[end] === '\\' ? 2 : 1;
        end = Math.min(source.length, end + 3);
      } else {
        end = skipQuoted(source, i, c, false);
      }
      const prefix = logical.trim();
      const atStart = depth === 0 && (prefix === '' || /^[rRuU]$/.test(prefix));
      const header = previous === null || /^\s*(?:async\s+def|def|class)\b[\s\S]*:\s*$/.test(previous);
      if (atStart && header) {
        const from = lineAt(source, i);
        const to = lineAt(source, Math.max(i, end - 1));
        for (let n = from; n <= to; n++) docLines.add(n);
      }
      logical += 'S';
      i = end;
      continue;
    }
    if ('([{'.includes(c)) depth += 1;
    else if (')]}'.includes(c)) depth = Math.max(0, depth - 1);
    logical += c;
    i += 1;
  }
  const prose = new Map(comments);
  const lines = splitLines(source);
  for (const n of docLines) if (!prose.has(n) && n <= lines.length) prose.set(n, lines[n - 1].trim());
  return prose;
}

/** The text with each inline code span (a run of N backticks up to the next run of exactly N)
 * removed, keeping its newlines so lines stay in place. */
function withoutCodeSpans(text) {
  const runs = [...text.matchAll(/`+/g)].map((m) => [m.index, m.index + m[0].length]);
  const out = [];
  let pos = 0;
  let k = 0;
  while (k < runs.length) {
    const [start, end] = runs[k];
    let close = -1;
    for (let j = k + 1; j < runs.length; j++) if (runs[j][1] - runs[j][0] === end - start) { close = j; break; }
    if (close < 0) { k += 1; continue; }
    out.push(text.slice(pos, start), '\n'.repeat((text.slice(start, runs[close][1]).match(/\n/g) ?? []).length));
    pos = runs[close][1];
    k = close + 1;
  }
  out.push(text.slice(pos));
  return out.join('');
}

const BLOCK_TAGS = new Set(('address article aside base basefont blockquote body caption center col colgroup dd details ' +
  'dialog dir div dl dt fieldset figcaption figure footer form frame frameset h1 h2 h3 h4 h5 h6 head header hr ' +
  'html iframe legend li link main menu menuitem nav noframes ol optgroup option p param search section summary ' +
  'table tbody td tfoot th thead title tr track ul').split(' '));
const indentOf = (line) => {
  let n = 0;
  for (const ch of line) { if (ch === ' ') n += 1; else if (ch === '\t') n += 4 - (n % 4); else break; }
  return n;
};

/** 1-based numbers of the lines inside fenced, indented and HTML blocks (CommonMark, simplified). */
function markdownCodeLines(lines) {
  const code = new Set();
  let fence = null; // { char, len }
  let html = null; // the regexp that ends the block, or 'blank'
  let indented = false;
  let list = null; // content indent of the open list item
  let paragraph = false; // the previous line continues a paragraph
  lines.forEach((line, k) => {
    const n = k + 1;
    const blank = line.trim() === '';
    const indent = indentOf(line);
    if (fence) {
      code.add(n);
      const close = new RegExp(`^\\s*${fence.char === '`' ? '`' : '~'}{${fence.len},}\\s*$`);
      if (close.test(line)) fence = null;
      return;
    }
    if (html) {
      if (html === 'blank') {
        if (blank) { html = null; return; }
        code.add(n);
        return;
      }
      code.add(n);
      if (html.test(line)) html = null;
      return;
    }
    if (indented) {
      if (blank || indent >= (list ?? 0) + 4) { if (!blank) code.add(n); return; }
      indented = false;
    }
    if (blank) { paragraph = false; return; }
    const item = /^(\s*)([-+*]|\d{1,9}[.)])(\s+|$)/.exec(line);
    if (item && indent <= (list ?? 0) + 3) list = item[1].length + item[2].length + Math.max(1, Math.min(4, item[3].length));
    else if (list !== null && indent === 0 && !paragraph) list = null;
    const fenceIndent = list === null ? 3 : list + 3;
    const open = /^(\s*)(`{3,}|~{3,})(.*)$/.exec(line);
    if (open && indent <= fenceIndent && !(open[2][0] === '`' && open[3].includes('`'))) {
      fence = { char: open[2][0], len: open[2].length };
      code.add(n);
      paragraph = false;
      return;
    }
    if (!item && !paragraph && indent >= (list ?? 0) + 4) {
      indented = true;
      code.add(n);
      return;
    }
    const t = line.trimStart();
    if (indent <= 3 && t.startsWith('<')) {
      const ends = [
        [/^<(script|pre|style|textarea)(\s|>|$)/i, /<\/(script|pre|style|textarea)>/i],
        [/^<!--/, /-->/],
        [/^<\?/, /\?>/],
        [/^<![A-Za-z]/, />/],
        [/^<!\[CDATA\[/, /\]\]>/],
      ];
      for (const [start, end] of ends) {
        if (start.test(t)) {
          code.add(n);
          html = end.test(t.slice(2)) ? null : end;
          paragraph = false;
          return;
        }
      }
      const tag = /^<\/?([A-Za-z][A-Za-z0-9-]*)(\s|\/?>|$)/.exec(t);
      const lone = /^(<[A-Za-z][A-Za-z0-9-]*(\s+[^>]*)?\/?>|<\/[A-Za-z][A-Za-z0-9-]*\s*>)\s*$/.test(t);
      if ((tag && BLOCK_TAGS.has(tag[1].toLowerCase())) || (lone && !paragraph)) {
        code.add(n);
        html = 'blank';
        paragraph = false;
        return;
      }
    }
    paragraph = !/^\s{0,3}(#{1,6}(\s|$)|([-*_])(\s*\3){2,}\s*$)/.test(line);
  });
  return code;
}

/** Lines outside code blocks; a code span may run over the lines of one paragraph (a run of
 * non-blank lines), so spans are removed per run. */
export function markdownProse(source) {
  const lines = splitLines(source);
  const code = markdownCodeLines(lines);
  const prose = new Map();
  let run = [];
  const flush = () => {
    if (!run.length) return;
    const cleaned = withoutCodeSpans(run.map(([, t]) => t).join('\n')).split('\n');
    run.forEach(([n], k) => prose.set(n, cleaned[k].trim()));
    run = [];
  };
  lines.forEach((text, k) => {
    if (!code.has(k + 1) && text.trim()) run.push([k + 1, text]);
    else flush();
  });
  flush();
  return prose;
}

const READERS = { python: pythonProse, markdown: markdownProse, js: jsProse, hcl: hclProse, hash: hashProse };

export function proseKind(path) {
  const name = basename(path);
  const byPrefix = Object.keys(PROSE_BY_PREFIX).find((p) => name.startsWith(p));
  return PROSE_BY_NAME[name] ?? PROSE_BY_EXT[extname(path)] ?? (byPrefix ? PROSE_BY_PREFIX[byPrefix] : null);
}

export function proseOf(path, source) {
  const kind = proseKind(path);
  return kind ? READERS[kind](source) : new Map();
}

function readText(file) {
  try {
    if (!statSync(file).isFile()) return null;
    return new TextDecoder('utf-8', { fatal: true }).decode(readFileSync(file));
  } catch {
    return null;
  }
}

/** `file:line: text` for each listed line that is prose holding a word. */
export function scan(linesByFile, root) {
  const found = [];
  for (const path of Object.keys(linesByFile).sort()) {
    if (!proseKind(path)) continue;
    const source = readText(join(root, path));
    if (source === null) continue;
    const prose = proseOf(path, source);
    const lines = splitLines(source);
    for (const n of [...new Set(linesByFile[path])].sort((a, b) => a - b)) {
      const text = (prose.get(n) ?? '').split(/\s+/).filter(Boolean).join(' ');
      if (text && WORDS.test(text) && n <= lines.length) found.push(`${path}:${n}: ${lines[n - 1].split(/\s+/).filter(Boolean).join(' ')}`);
    }
  }
  return found;
}

export function main(argv, { cwd = process.cwd(), out = process.stdout, err = process.stderr } = {}) {
  const args = [...argv];
  let base = null;
  if (args.length && args[0] !== '--') base = args.shift();
  if (args[0] === '--') args.shift();
  const git = (...a) => execFileSync('git', ['-c', 'core.quotepath=off', ...a], { cwd: root, encoding: 'utf8', maxBuffer: 1 << 28, stdio: ['ignore', 'pipe', 'pipe'] });
  let root;
  try {
    root = repoRoot(cwd);
  } catch {
    err.write('claims-scan: not inside a git checkout\n');
    return 2;
  }
  if (base === null) {
    const cfg = loadProject(root);
    if (!cfg) {
      err.write('claims-scan: no .claude/project.json: pass BASE\n');
      return 2;
    }
    base = `origin/${cfg.vcs.base}`;
  }
  let fork;
  try {
    fork = git('merge-base', base, 'HEAD').trim();
  } catch {
    err.write(`claims-scan: no merge base with ${base}\n`);
    return 2;
  }
  let lines;
  let untracked;
  try {
    lines = addedLines(git('diff', '-U0', '--no-color', '--no-ext-diff', '--no-renames', '--diff-filter=AM', fork, '--', ...args));
    untracked = git('ls-files', '-z', '--others', '--exclude-standard', '--', ...args).split('\0').filter(Boolean);
  } catch (e) {
    err.write(`claims-scan: git failed: ${String(e.stderr ?? e.message).trim()}\n`);
    return 2;
  }
  for (const path of untracked) {
    let text;
    try {
      text = readFileSync(join(root, path), 'utf8');
    } catch {
      continue;
    }
    lines[path] = Array.from({ length: splitLines(text).length }, (_, k) => k + 1);
  }
  const found = scan(lines, root);
  for (const row of found) out.write(`${row}\n`);
  err.write(`claims-scan: ${found.length} line(s) to clear\n`);
  return 0;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) process.exitCode = main(process.argv.slice(2));
