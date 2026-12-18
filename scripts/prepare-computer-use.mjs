import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync, writeFileSync, copyFileSync, cpSync, chmodSync, rmSync } from 'node:fs';
import { resolve, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
import { execFileSync } from 'node:child_process';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..');
export const version = '0.76.3';
const sha256 = bytes => createHash('sha256').update(bytes).digest('hex');
// Fixed official release checksums; do not resolve "latest" at build time.
const releases = {
  'win32-x64': ['windows-x86_64-binary.zip', 'be2aee04a0cb2b9167910f1a34e5a42c7d01d6493dd3123de315cd63ad0899a4'],
  'win32-arm64': ['windows-arm64-binary.zip', '7c56a0191809dc0ad43db84d7d2d4c77151236d3025cbcd9d549cd47d91e2b44'],
  'darwin-universal': ['darwin-universal-binary.tar.gz', '8539eea9a9986ae76a897b0ce0c274a922398c9eb0c49039c5c1fdd11b5860ab'],
  'linux-x64': ['linux-x86_64-binary.tar.gz', '51961012e8789e25049085e0c2190c6d2ebda5eef2b8215e4260cb7a99c020fc'],
  'linux-arm64': ['linux-arm64-binary.tar.gz', '643bdd302a45a47abc7f9d92376060f39f977ecb6d10c05c50cd0547eb263f18'],
};
const targets = {
  'x86_64-pc-windows-msvc': ['win32', 'x64'], 'aarch64-pc-windows-msvc': ['win32', 'arm64'],
  'x86_64-apple-darwin': ['darwin', 'x64'], 'aarch64-apple-darwin': ['darwin', 'arm64'],
  'universal-apple-darwin': ['darwin', 'universal'],
  'x86_64-unknown-linux-gnu': ['linux', 'x64'], 'aarch64-unknown-linux-gnu': ['linux', 'arm64'],
};

export function computerUseDistribution({ platform = process.platform, arch = process.arch, target } = {}) {
  target ??= Object.entries(targets).find(([, value]) => value[0] === platform && value[1] === arch)?.[0];
  const selected = targets[target];
  if (!selected) throw new Error('Unsupported computer-use build target: ' + (target ?? platform + '/' + arch));
  const [os, cpu] = selected;
  const [suffix, digest] = releases[os + '-' + (os === 'darwin' ? 'universal' : cpu)];
  const executable = os === 'win32' ? 'cua-driver.exe' : 'cua-driver';
  const binaries = os === 'win32'
    ? [executable, 'cua-driver-uia.exe', 'cua-cursor-theme.exe'] : [executable, 'cua-cursor-theme'];
  return { target, platform: os, arch: os === 'darwin' ? 'universal' : cpu,
    archive: 'cua-driver-rs-' + version + '-' + suffix, digest, executable, binaries };
}

/** Separate target directories prevent cross-builds from overwriting host tools. */
export async function prepareComputerUse({ projectRoot = root, platform = process.platform, arch = process.arch, target, signingIdentity = '-', requireSigningIdentity = false } = {}) {
  const distribution = computerUseDistribution({ platform, arch, target });
  const { archive, digest, binaries } = distribution;
  if (distribution.platform === 'darwin' && requireSigningIdentity && (!signingIdentity || signingIdentity === '-')) {
    throw new Error('Signed macOS computer-use helpers require APPLE_SIGNING_IDENTITY or a configured signing identity.');
  }
  const cache = resolve(projectRoot, '.local/computer-use');
  mkdirSync(cache, { recursive: true });
  const file = resolve(cache, archive);
  if (!existsSync(file) || sha256(readFileSync(file)) !== digest) {
    const response = await fetch('https://github.com/trycua/cua/releases/download/cua-driver-rs-v' + version + '/' + archive);
    if (!response.ok) throw new Error('Cua Driver download failed (' + response.status + ').');
    const bytes = Buffer.from(await response.arrayBuffer());
    if (sha256(bytes) !== digest) throw new Error('Cua Driver archive checksum mismatch.');
    writeFileSync(file, bytes);
  }
  const runtime = resolve(cache, 'runtime-' + distribution.target);
  mkdirSync(runtime, { recursive: true });
  execFileSync(process.platform === 'win32' ? 'tar.exe' : 'tar', ['-xf', file, '-C', runtime], { windowsHide: true });
  const destination = resolve(projectRoot, 'apps/desktop/src-tauri/resources/computer-use', distribution.target);
  mkdirSync(destination, { recursive: true });
  const files = {};
  for (const name of binaries) {
    const output = resolve(destination, name);
    const source = resolve(runtime, name);
    // Windows locks a running executable. Reusing the same pinned bytes also
    // lets packaging and startup coexist with an active computer-use task.
    if (!existsSync(output) || sha256(readFileSync(output)) !== sha256(readFileSync(source))) {
      copyFileSync(source, output);
    }
    if (distribution.platform !== 'win32') chmodSync(output, 0o755);
    if (distribution.platform === 'darwin' && process.platform === 'darwin') {
      const flags = signingIdentity === '-' ? [] : ['--options', 'runtime', '--timestamp'];
      execFileSync('codesign', ['--force', '--sign', signingIdentity, ...flags, output], { stdio: 'pipe' });
      rmSync(`${output}.cstemp`, { force: true });
    }
    // macOS resources are signed before Tauri copies them. Hash the shipped
    // bytes, after signing, so launch verification still succeeds in the app.
    files[name] = sha256(readFileSync(output));
  }
  if (distribution.platform === 'linux' && existsSync(resolve(runtime, 'wayland-helper'))) {
    cpSync(resolve(runtime, 'wayland-helper'), resolve(destination, 'wayland-helper'), { recursive: true });
  }
  writeFileSync(resolve(destination, 'manifest.json'), JSON.stringify({ version, target: distribution.target,
    platform: distribution.platform, arch: distribution.arch, executable: distribution.executable,
    archiveSha256: digest, files }, null, 2));
  copyFileSync(resolve(projectRoot, 'scripts/licenses/cua-driver-MIT.txt'), resolve(destination, 'LICENSE.txt'));
  return destination;
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  prepareComputerUse({ target: process.argv[2] }).then(path => console.log(path)).catch(error => { console.error(error.message); process.exitCode = 1; });
}
