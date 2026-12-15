import assert from 'node:assert/strict';
import { existsSync, mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { distribution, prepareGit } from './prepare-git.mjs';

test('embedded Git matches the target architecture, including cross builds', () => {
  assert.equal(distribution('aarch64-apple-darwin'), 'darwin-arm64');
  assert.equal(distribution('x86_64-pc-windows-msvc'), 'win32-x64');
  assert.equal(distribution('armv7-unknown-linux-gnueabihf'), 'linux-arm');
  assert.equal(distribution('x86_64-unknown-linux-gnu'), 'linux-x64');
});

test('unsupported targets and damaged downloads fail before extraction', async t => {
  const projectRoot = mkdtempSync(join(tmpdir(), 'workflow-git-test-'));
  t.after(() => rmSync(projectRoot, { recursive: true, force: true }));
  let requests = 0;
  const fetcher = async () => {
    requests++;
    return new Response('corrupt archive');
  };
  await assert.rejects(prepareGit({ target: 'unknown', projectRoot, fetcher }), /Unsupported Git target/);
  assert.equal(requests, 0);
  await assert.rejects(prepareGit({ target: 'aarch64-apple-darwin', projectRoot, fetcher }), /checksum mismatch/);
  assert.equal(requests, 1);
  assert.equal(existsSync(join(projectRoot, '.local/workflow-git/darwin-arm64')), false);
});
