import { readFileSync, readdirSync, existsSync, mkdirSync, mkdtempSync, writeFileSync, rmSync } from 'node:fs';
import { createRequire } from 'node:module';
import { execFileSync } from 'node:child_process';
import { dirname, isAbsolute, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseEnv } from 'node:util';
import { parseSigningConfig } from './signing-config.mjs';
import { checkMacKeychain, buildMacKeychainPackage, runBuild } from './signing-macos.mjs';
import { prepareComputerUse } from './prepare-computer-use.mjs';
import { hostWindowsTarget, prepareOpenSsh } from './prepare-openssh.mjs';
import { prepareGit } from './prepare-git.mjs';
import { prepareShims } from './prepare-shims.mjs';
import { renameReleaseInstallers } from './release-names.mjs';
import { runLocalTests } from './test-local.mjs';
import { configuredUpdaterPubkey, signUpdaterPackage, updaterSigningEnvironment, withoutUpdaterKey, workspaceVersion } from './updater-signing.mjs';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..');
export const signingVariables = [
  'APPLE_CERTIFICATE', 'APPLE_CERTIFICATE_PASSWORD', 'APPLE_SIGNING_IDENTITY',
  'APPLE_API_ISSUER', 'APPLE_API_KEY', 'APPLE_API_KEY_PATH',
  'APPLE_ID', 'APPLE_PASSWORD', 'APPLE_TEAM_ID',
  'APPLE_NOTARY_PROFILE',
  'TAURI_SIGNING_PRIVATE_KEY', 'TAURI_SIGNING_PRIVATE_KEY_PATH', 'TAURI_SIGNING_PRIVATE_KEY_PASSWORD',
];

// Never echo local file contents or credentials, including in parse errors.
export function prepareBuild({ platform, signed, environment, localEnvironment = '', signingConfig = null }) {
  if (!['darwin', 'win32', 'linux'].includes(platform)) throw new Error('Unsupported desktop build host.');
  const env = { ...environment };
  let config = {
    bundle: {
      macOS: { signingIdentity: null },
      windows: { certificateThumbprint: null, signCommand: null },
    },
  };
  // Do not inherit a hidden Tauri configuration override into a release build.
  delete env.TAURI_CONFIG;
  if (!signed) {
    for (const key of signingVariables) delete env[key];
    // Apple Silicon requires an ad-hoc signature, even for local unsigned builds.
    if (platform === 'darwin') config.bundle.macOS.signingIdentity = '-';
  } else {
    if (platform === 'linux') throw new Error('Linux package signing is not configured by this script.');
    let local;
    try { local = parseEnv(localEnvironment); } catch { throw new Error('Invalid release/.env.local format.'); }
    for (const key of signingVariables) {
      if (!env[key]?.trim() && local[key]?.trim()) env[key] = local[key];
      if (!env[key]?.trim()) delete env[key];
    }
    if (signingConfig) {
      config = parseSigningConfig(signingConfig);
    }
    if (platform === 'darwin') {
      const identity = env.APPLE_SIGNING_IDENTITY || config.bundle?.macOS?.signingIdentity;
      if (identity?.trim() === '-' || (!identity?.trim() && !env.APPLE_CERTIFICATE)) {
        throw new Error('Signed macOS builds require a Developer ID identity or APPLE_CERTIFICATE.');
      }
      const api = ['APPLE_API_ISSUER', 'APPLE_API_KEY', 'APPLE_API_KEY_PATH'];
      const account = ['APPLE_ID', 'APPLE_PASSWORD', 'APPLE_TEAM_ID'];
      const complete = keys => keys.every(key => Boolean(env[key]));
      const present = keys => keys.some(key => Boolean(env[key]));
      const profile = env.APPLE_NOTARY_PROFILE;
      if (profile) {
        if (present(api) || present(account) || env.APPLE_CERTIFICATE || env.APPLE_CERTIFICATE_PASSWORD) {
          throw new Error('Keychain notarization must not be combined with Apple API/account credentials or certificate imports.');
        }
        if (!/^Developer ID Application: .+ \([A-Z0-9]+\)$/.test(identity || '')) {
          throw new Error('Keychain notarization requires the full Developer ID Application identity.');
        }
        config.bundle ??= {};
        config.bundle.macOS ??= {};
        config.bundle.macOS.signingIdentity = identity;
        config.bundle.macOS.hardenedRuntime = true;
      } else if ((present(api) && present(account)) || !(complete(api) || complete(account))) {
        throw new Error('Configure exactly one complete macOS notarization authentication method.');
      }
      if (env.APPLE_API_KEY_PATH && !isAbsolute(env.APPLE_API_KEY_PATH)) {
        throw new Error('APPLE_API_KEY_PATH must be an absolute path.');
      }
    } else {
      const windows = config.bundle?.windows;
      if (!windows?.certificateThumbprint?.trim() && !(typeof windows?.signCommand === 'string' ? windows.signCommand.trim() : windows?.signCommand)) {
        throw new Error('Signed Windows builds require a certificate thumbprint or signing command in the local config.');
      }
      if (windows?.certificateThumbprint?.trim() && !windows.timestampUrl?.trim()) {
        throw new Error('Configure the certificate provider timestamp URL for Windows signing.');
      }
    }
  }
  return { env, config };
}

/** Signed Windows NSIS installers of this version, which also serve as in-app update packages. */
export function windowsUpdaterInstallers(directory, version) {
  if (!existsSync(directory)) return [];
  return readdirSync(directory).filter(name => name.includes(`-${version}-Windows-`) && name.endsWith('-Setup.exe')).sort();
}

export function parseArguments(args) {
  let signed = false;
  let mode;
  let check = false;
  let skipTests = false;
  const forwarded = [];
  for (let i = 0; i < args.length; i++) {
    const arg = args[i];
    if (arg === '--signed' || arg === '--unsigned') {
      if (mode) throw new Error('Choose one signing mode.');
      mode = arg;
      signed = arg === '--signed';
    } else if (arg === '--check' && !check) {
      check = true;
    } else if (arg === '--skip-tests' && !skipTests) {
      skipTests = true;
    } else if (['--target', '--bundles'].includes(arg)) {
      if (forwarded.includes(arg)) throw new Error(`Specify ${arg} only once.`);
      const value = args[++i];
      if (!value || value.startsWith('-')) throw new Error(`Missing value for ${arg}.`);
      forwarded.push(arg, value);
    } else {
      throw new Error('Usage: pnpm desktop:package [--unsigned|--signed] [--check] [--skip-tests] [--target TRIPLE] [--bundles FORMAT,...]');
    }
  }
  if (check && !signed) throw new Error('--check requires --signed.');
  return { signed, forwarded, ...(check ? { check } : {}), ...(skipTests ? { skipTests } : {}) };
}

// PipeWire loads these client components with dlopen; linuxdeploy only discovers
// linked libraries. Resolve the build host's SDK paths rather than assuming x64.
export function linuxAppImageFiles({ projectRoot = root, env = process.env, capture = execFileSync } = {}) {
  const variable = name => capture('pkg-config', [`--variable=${name}`, 'libpipewire-0.3'],
    { env, encoding: 'utf8' }).trim();
  const libdir = variable('libdir');
  const moduledir = variable('moduledir');
  if (!isAbsolute(libdir) || !isAbsolute(moduledir)) {
    throw new Error('PipeWire pkg-config must provide absolute libdir and moduledir paths.');
  }
  const files = {
    'usr/lib/spa-0.2/support/libspa-support.so': resolve(libdir, 'spa-0.2/support/libspa-support.so'),
    'usr/lib/pipewire-0.3/libpipewire-module-protocol-native.so': resolve(moduledir, 'libpipewire-module-protocol-native.so'),
    'usr/lib/pipewire-0.3/libpipewire-module-client-node.so': resolve(moduledir, 'libpipewire-module-client-node.so'),
    'usr/share/dog.codes/pipewire/client.conf': resolve(projectRoot, 'apps/desktop/src-tauri/resources/appimage/client.conf'),
    'usr/bin/dogcodes-appimage': resolve(projectRoot, 'apps/desktop/src-tauri/resources/appimage/launch.sh'),
    'usr/share/applications/dog.codes.desktop': resolve(projectRoot, 'apps/desktop/src-tauri/resources/appimage/dog.codes.desktop'),
  };
  for (const path of Object.values(files)) {
    if (!existsSync(path)) throw new Error(`Missing AppImage PipeWire client resource: ${path}`);
  }
  return files;
}

async function main() {
  const { signed, forwarded, check, skipTests } = parseArguments(process.argv.slice(2));
  const envPath = resolve(root, 'release/.env.local');
  const configPath = resolve(root, 'release/tauri.signing.local.json');
  const { env, config } = prepareBuild({
    platform: process.platform, signed, environment: process.env,
    localEnvironment: signed && existsSync(envPath) ? readFileSync(envPath, 'utf8') : '',
    signingConfig: signed && existsSync(configPath) ? readFileSync(configPath, 'utf8') : null,
  });
  const desktop = resolve(root, 'apps/desktop');
  const require = createRequire(resolve(desktop, 'package.json'));
  const cli = resolve(dirname(require.resolve('@tauri-apps/cli/package.json')), 'tauri.js');
  const target = forwarded.includes('--target') ? forwarded[forwarded.indexOf('--target') + 1] : undefined;
  const bundles = forwarded.includes('--bundles') ? forwarded[forwarded.indexOf('--bundles') + 1] : undefined;
  if (process.platform === 'linux' && (!bundles || bundles.split(',').includes('appimage'))) {
    config.bundle.linux = { appimage: { files: linuxAppImageFiles({ env }) } };
  }
  const keychain = signed && process.platform === 'darwin' && env.APPLE_NOTARY_PROFILE;
  // Release packages also carry in-app update signatures: fail before a long build.
  const updaterSigning = signed && (keychain || process.platform === 'win32');
  if (updaterSigning) { updaterSigningEnvironment(env, root); configuredUpdaterPubkey(root); }
  if (keychain) await checkMacKeychain({ root, env, config, target, bundles });
  if (signed && process.platform === 'win32' && !config.bundle.windows.signCommand) {
    await runBuild('powershell.exe', ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', resolve(root, 'scripts/check-windows-signing.ps1'),
      '-CertificateThumbprint', config.bundle.windows.certificateThumbprint], { cwd: root, env });
  }
  if (check) {
    if (!keychain && process.platform !== 'win32') throw new Error('--check on macOS currently requires APPLE_NOTARY_PROFILE.');
    if (process.platform === 'win32' && config.bundle.windows.signCommand) throw new Error('Check custom signing providers using their own diagnostic command.');
    console.log('Signing prerequisites verified. No package was built or submitted.');
    return;
  }
  if (!skipTests) await runLocalTests();
  console.log(signed ? 'Building with local signing settings.' : 'Building without distribution signing or notarization.');
  const computerUse = await prepareComputerUse({ target,
    signingIdentity: signed ? env.APPLE_SIGNING_IDENTITY || config.bundle.macOS?.signingIdentity || '-' : '-',
    requireSigningIdentity: signed && process.platform === 'darwin' });
  const shims = prepareShims({
    signingIdentity: signed ? env.APPLE_SIGNING_IDENTITY || config.bundle.macOS?.signingIdentity || '-' : '-',
    requireSigningIdentity: signed && process.platform === 'darwin' });
  const openssh = await prepareOpenSsh({ target: target ?? hostWindowsTarget() });
  const portableGit = await prepareGit({ target,
    signingIdentity: signed ? env.APPLE_SIGNING_IDENTITY || config.bundle.macOS?.signingIdentity || '-' : '-' });
  config.bundle.resources = { [portableGit]: 'workflow-git/', '../../../LICENSE': 'licenses/dogcodes-LICENSE.txt', '../src/assets/licenses/': 'licenses/agent-icons/', ...(computerUse ? { [computerUse]: 'computer-use/' } : {}), [shims]: 'shim/', ...(openssh ? { [openssh]: 'openssh/' } : {}) };
  // Keep merged signing settings (including provider commands) out of argv.
  let stage;
  try {
    let configArgument = JSON.stringify(config);
    if (signed) {
      const privateRoot = resolve(root, 'release/private');
      mkdirSync(privateRoot, { recursive: true });
      stage = mkdtempSync(resolve(privateRoot, 'signing-'));
      configArgument = resolve(stage, 'tauri.signing.json');
      writeFileSync(configArgument, JSON.stringify(config), { mode: 0o600 });
    }
    if (keychain) {
      await buildMacKeychainPackage({ root, env, config, cli, configArgument,
        target, bundles });
    } else {
      await runBuild(process.execPath, [cli, 'build', '--config', configArgument, ...forwarded, '--', '--locked'], { cwd: desktop, env: withoutUpdaterKey(env) });
    }
    const metadata = JSON.parse(execFileSync('cargo', ['metadata', '--format-version', '1', '--no-deps', '--locked'], { cwd: root, encoding: 'utf8' }));
    const bundleDirectory = resolve(metadata.target_directory, ...(target ? [target] : []), 'release', 'bundle');
    renameReleaseInstallers(bundleDirectory);
    if (updaterSigning && process.platform === 'win32' && (!bundles || bundles.split(',').includes('nsis'))) {
      // Sign the final Authenticode-signed installer; the updater runs this same file.
      const version = workspaceVersion(root);
      const installers = windowsUpdaterInstallers(resolve(bundleDirectory, 'nsis'), version);
      if (!installers.length) throw new Error('No NSIS installer of this version to sign for in-app updates.');
      for (const name of installers) {
        await signUpdaterPackage({ root, cli, file: resolve(bundleDirectory, 'nsis', name), version, env, run: runBuild });
      }
    }
  } finally {
    if (stage) rmSync(stage, { recursive: true, force: true });
  }
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main().catch(error => { console.error(error.message); process.exitCode = 1; });
}
