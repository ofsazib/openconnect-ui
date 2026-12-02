// Task 034 AC 4 / AC 7 local stand-in: scripts/release/install-test.sh runs only in GitHub
// Actions (it installs into /Applications and uses sudo). Off CI it refuses before running any
// tool: stub `brew`, `sudo`, `security` and `open` first on PATH record any call.
// Run: node --test 'scripts/tests/*.test.mjs' (scripts/app-test.sh runs it in `make test`).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { dirname, join } from 'node:path';
import { chmodSync, existsSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..', '..');
const SCRIPT = join(ROOT, 'scripts/release/install-test.sh');

const ROWS = [
  [{}, ['c.rb', 'dev.ofsazib.openconnect-ui'], 'runs only in GitHub Actions'],
  [{ CI: 'true' }, ['c.rb', 'dev.ofsazib.openconnect-ui'], 'runs only in GitHub Actions'],
  [{ GITHUB_ACTIONS: 'true' }, ['c.rb', 'dev.ofsazib.openconnect-ui'], 'runs only in GitHub Actions'],
  [{ CI: '1', GITHUB_ACTIONS: 'true' }, ['c.rb', 'dev.ofsazib.openconnect-ui'], 'runs only in GitHub Actions'],
  [{ CI: 'true', GITHUB_ACTIONS: 'true' }, ['c.rb'], 'usage:'],
  [{ CI: 'true', GITHUB_ACTIONS: 'true' }, ['missing.rb', 'dev.ofsazib.openconnect-ui'], 'is not a file'],
  [{ CI: 'true', GITHUB_ACTIONS: 'true' }, ['c.rb', "x'; touch pwned; '"], 'is not a bundle id'],
];

for (const [env, args, errPart] of ROWS) {
  test(`install-test ${JSON.stringify(env)} ${JSON.stringify(args)} → exit 2, no tool run`, () => {
    const dir = mkdtempSync(join(tmpdir(), 'ocui-install-test-'));
    try {
      const marker = join(dir, 'called');
      for (const tool of ['brew', 'sudo', 'security', 'open', 'pfctl']) {
        writeFileSync(join(dir, tool), `#!/bin/sh\necho ${tool} >> '${marker}'\n`);
        chmodSync(join(dir, tool), 0o755);
      }
      writeFileSync(join(dir, 'c.rb'), 'cask\n');
      const r = spawnSync('bash', [SCRIPT, ...args.map((a) => (a.endsWith('.rb') ? join(dir, a) : a))], {
        encoding: 'utf8',
        cwd: dir,
        env: { PATH: `${dir}:/usr/bin:/bin`, HOME: dir, ...env },
      });
      assert.equal(r.status, 2, r.stderr);
      assert.ok(r.stderr.includes(errPart), r.stderr);
      assert.equal(existsSync(marker), false, 'a tool ran');
      assert.equal(existsSync(join(dir, 'pwned')), false);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
}
