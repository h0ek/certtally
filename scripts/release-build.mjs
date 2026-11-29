import {checkPins,manifestPin} from './trust-pins.mjs';
import { execFileSync } from 'node:child_process';
import { constants } from 'node:fs';
import { chmod, copyFile, lstat, mkdir, open, readFile, readdir, writeFile } from 'node:fs/promises';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { artifactNames, hashArtifact, parseReleaseTag, verifyDirectory } from './release-signing.mjs';

const root = fileURLToPath(new URL('../', import.meta.url));
const maxArtifact = 1024 * 1024 * 1024;
const licensesName = 'THIRD-PARTY-LICENSES.tar.gz';

export function checkedVersion(versions, ref = '') {
  const version = versions[0];
  if (typeof version !== 'string' || versions.some(value => value !== version)) throw Error('Application versions are invalid or disagree');
  parseReleaseTag(`v${version}`);
  if (ref.startsWith('refs/tags/')) {
    const tag = ref.slice('refs/tags/'.length);
    parseReleaseTag(tag);
    if (tag !== `v${version}`) throw Error('Release tag does not match application version');
  }
  return version;
}

export function candidateName(version, platform) {
  checkedVersion([version]);
  if (platform === 'linux-x86_64') return `certtally-${version}-${platform}.AppImage`;
  if (platform === 'windows-x86_64') return `certtally-${version}-${platform}.exe`;
  throw Error('Unsupported release target');
}

export function checkHeader(bytes, platform) {
  if (platform === 'linux-x86_64') {
    if (bytes.length < 64 || !bytes.subarray(0, 4).equals(Buffer.from([0x7f, 0x45, 0x4c, 0x46])) || bytes[4] !== 2 || bytes[5] !== 1 || !bytes.subarray(8, 11).equals(Buffer.from([0x41, 0x49, 2])) || bytes.readUInt16LE(18) !== 62) throw Error('Expected x86_64 type-2 AppImage');
  } else if (platform === 'windows-x86_64') {
    if (bytes.length < 64 || bytes.readUInt16LE(0) !== 0x5a4d) throw Error('Expected x86_64 PE executable');
    const offset = bytes.readUInt32LE(60);
    if (offset < 64 || offset > bytes.length - 26 || bytes.readUInt32LE(offset) !== 0x4550 || bytes.readUInt16LE(offset + 4) !== 0x8664 || bytes.readUInt16LE(offset + 24) !== 0x20b || (bytes.readUInt16LE(offset + 22) & 0x2000) !== 0) throw Error('Expected x86_64 PE executable');
  } else throw Error('Unsupported release target');
}

async function checkArtifact(path, platform) {
  const info = await lstat(path);
  if (!info.isFile() || info.size < 64 || info.size > maxArtifact) throw Error('Invalid release candidate file');
  const handle = await open(path, 'r');
  try {
    const head = Buffer.alloc(Math.min(info.size, 65536));
    const { bytesRead } = await handle.read(head, 0, head.length, 0);
    checkHeader(head.subarray(0, bytesRead), platform);
  } finally { await handle.close(); }
}

async function configuration(ref = process.env.GITHUB_REF ?? '') {
  const json = async name => JSON.parse(await readFile(join(root, name), 'utf8'));
  const pkg = await json('package.json');
  const lock = await json('package-lock.json');
  const tauri = await json('src-tauri/tauri.conf.json');
  const metadata = JSON.parse(execFileSync('cargo', ['metadata', '--locked', '--no-deps', '--format-version', '1'], { cwd: root, encoding: 'utf8', maxBuffer: 8 * 1024 * 1024 }));
  const members = metadata.packages.filter(item => metadata.workspace_members.includes(item.id));
  if (members.length !== 3 || !members.some(item => item.name === 'certtally')) throw Error('Unexpected Rust workspace');
  const version = checkedVersion([pkg.version, lock.version, lock.packages?.['']?.version, tauri.version, ...members.map(item => item.version)], ref);
  const tagged = ref.startsWith('refs/tags/');
  const readPin = async name => (await readFile(join(root,name),'utf8')).trim();
  checkPins(await readPin('release/trust/update-public-key.hex'),await readPin('templates/trust/catalog-public-key.hex'),tagged);
  if (tagged) {
    execFileSync(process.execPath, ['scripts/catalogue-signing.mjs', '--release-check'], { cwd: root, stdio: 'inherit' });
  }
  return { version, target: metadata.target_directory };
}

async function stage(platform) {
  const { version, target } = await configuration();
  const name = candidateName(version, platform);
  const linux = platform === 'linux-x86_64';
  if (process.arch !== 'x64' || process.platform !== (linux ? 'linux' : 'win32')) throw Error('Release candidates must be built on the matching native platform');
  const release = join(target, 'release');
  let source = join(release, 'certtally.exe');
  if (linux) {
    const directory = join(release, 'bundle', 'appimage');
    const images = (await readdir(directory)).filter(entry => entry.endsWith('.AppImage'));
    if (images.length !== 1) throw Error('Expected exactly one freshly built AppImage');
    source = join(directory, images[0]);
    const output = execFileSync(join(release, 'certtally'), ['--version'], { encoding: 'utf8', timeout: 10000 }).trim();
    if (output !== `CertTally ${version}`) throw Error('Built application version mismatch');
  }
  await checkArtifact(source, platform);
  const directory = join(root, '.build', 'release-candidate');
  await mkdir(directory, { recursive: true });
  const destination = join(directory, name);
  await copyFile(source, destination, constants.COPYFILE_EXCL);
  if (linux) await chmod(destination, 0o755);
  await checkArtifact(destination, platform);
  console.log(`Staged ${name}`);
}

export async function prepareChecksums(directory, tag, pin) {
  const manifest = await verifyDirectory(directory, tag, pin);
  for (const artifact of manifest.artifacts) await checkArtifact(join(directory, artifact.filename), artifact.target);
  const names = ['SHA256SUMS', 'certtally-release.json', 'certtally-release.sig', licensesName, ...artifactNames(tag)];
  const entries = await readdir(directory);
  if (entries.some(name => !names.includes(name))) throw Error('Unexpected files in release directory');
  const { sha256 } = await hashArtifact(join(directory, licensesName));
  const sums = [...manifest.artifacts.map(item => `${item.sha256}  ${item.filename}`), `${sha256}  ${licensesName}`, ''].join('\n');
  const path = join(directory, 'SHA256SUMS');
  try { await writeFile(path, sums, { flag: 'wx' }); } catch (error) {
    if (error.code !== 'EEXIST' || !(await lstat(path)).isFile() || await readFile(path, 'utf8') !== sums) throw error;
  }
  return sums;
}

async function main(args) {
  if (args.length === 1 && args[0] === 'check') {
    console.log(`Release inputs agree: ${(await configuration()).version}`);
  } else if (args.length === 2 && args[0] === 'classify') {
    console.log(parseReleaseTag(args[1]).prerelease ? 'prerelease' : 'stable');
  } else if (args.length === 2 && args[0] === 'stage') {
    await stage(args[1]);
  } else if (args.length === 3 && args[0] === 'prepare') {
    const pin = (await readFile(join(root, 'release/trust/update-public-key.hex'), 'utf8')).trim();
    parseReleaseTag(args[2]);
    await configuration(`refs/tags/${args[2]}`);
    await prepareChecksums(resolve(args[1]), args[2], await manifestPin(args[2],pin));
    console.log('Signed artifacts verified and SHA256SUMS ready. No files uploaded.');
  } else throw Error('Usage: node scripts/release-build.mjs check | classify TAG | stage PLATFORM | prepare DIRECTORY TAG');
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) main(process.argv.slice(2)).catch(error => { console.error(error.message); process.exitCode = 1; });
