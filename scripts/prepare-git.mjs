// Source of the release pins: dugite 3.3.4, script/embedded-git.json.
import { createHash } from 'node:crypto';
import { execFileSync } from 'node:child_process';
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const scripts = dirname(fileURLToPath(import.meta.url));
const releases = JSON.parse(readFileSync(resolve(scripts, 'workflow-git/releases.json')));
const sha = bytes => createHash('sha256').update(bytes).digest('hex');
export function distribution(target) {
  if (!target) return process.platform + '-' + process.arch;
  const platform = target.includes('darwin') ? 'darwin' : target.includes('windows') ? 'win32' : target.includes('linux') ? 'linux' : '';
  const arch = { aarch64: 'arm64', x86_64: 'x64', i686: 'ia32', armv7: 'arm' }[target.split('-')[0]];
  return platform + '-' + arch;
}

export async function prepareGit({ target, signingIdentity = '-', projectRoot = resolve(scripts, '..'), fetcher = fetch } = {}) {
  const key = distribution(target);
  const release = releases[key];
  if (!release) throw new Error('Unsupported Git target ' + key);
  const cache = resolve(projectRoot, '.local/workflow-git');
  mkdirSync(cache, { recursive: true });
  const archive = resolve(cache, release.name);
  if (!existsSync(archive) || sha(readFileSync(archive)) !== release.checksum) {
    const response = await fetcher(release.url, { signal: AbortSignal.timeout(180000) });
    if (!response.ok) throw new Error('Embedded Git download failed ' + response.status);
    const bytes = Buffer.from(await response.arrayBuffer());
    if (sha(bytes) !== release.checksum) throw new Error('Embedded Git checksum mismatch');
    writeFileSync(archive, bytes);
  }
  const out = resolve(cache, key);
  rmSync(out, { recursive: true, force: true });
  mkdirSync(out, { recursive: true });
  const windows = key.startsWith('win32-');
  const stage = windows ? out : mkdtempSync(resolve(tmpdir(), 'workflow-git-'));
  try {
    execFileSync('tar', ['-xzf', archive, '-C', stage]);
    if (windows) {
      // Keep MSYS, its DLLs, templates and notices in their original layout.
      if (!existsSync(resolve(out, 'cmd/git.exe'))) throw new Error('Missing Git for Windows');
    } else {
      // No credential manager, hooks, GUI, LFS or shell scripts.
      const helpers = 'libexec/git-core/';
      for (const name of ['bin/git', ...['git-upload-pack', 'git-receive-pack', 'git-remote-http', 'git-remote-https'].map(n => helpers + n)]) {
        const dest = resolve(out, name);
        mkdirSync(dirname(dest), { recursive: true });
        copyFileSync(resolve(stage, name), dest);
        if (key.startsWith('darwin-')) {
          execFileSync('codesign', ['--force', '--options', 'runtime', '--sign', signingIdentity, dest]);
        }
      }
    }
    copyFileSync(resolve(scripts, 'workflow-git/COPYING'), resolve(out, 'COPYING'));
    writeFileSync(resolve(out, 'SOURCE.txt'), 'Git 2.56.1 (GPLv2)\nhttps://github.com/git/git/tree/v2.56.1\nhttps://github.com/desktop/dugite-native/tree/v2.56.1-1\n' + release.url + '\n');
    return out;
  } finally {
    if (!windows) rmSync(stage, { recursive: true, force: true });
  }
}
