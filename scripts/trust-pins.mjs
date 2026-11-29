import {createPublicKey} from 'node:crypto';
import {readFile, rename, writeFile, mkdtemp, rm} from 'node:fs/promises';
import {execFileSync} from 'node:child_process';
import {dirname, join} from 'node:path';
import {fileURLToPath} from 'node:url';

const valid = value => /^[0-9a-f]{64}$/u.test(value) && !/^0+$/u.test(value);
export function checkPins(update, catalogue, required = false) {
  for (const pin of [update,catalogue]) {
    if (!(pin === 'UNCONFIGURED' && !required) && !valid(pin)) throw Error('Missing or invalid Ed25519 trust pin');
  }
  if (valid(update) && update === catalogue) throw Error('Update and catalogue keys must be independent');
}

export function rotatedPin(current, expected, publicPem, other) {
  if (!valid(current) || current !== expected) throw Error('Installed pin differs from the reviewed outgoing key');
  if (!/^-----BEGIN PUBLIC KEY-----/.test(publicPem.trimStart())) throw Error('Expected a public Ed25519 PEM');
  const key = createPublicKey(publicPem);
  if (key.asymmetricKeyType !== 'ed25519') throw Error('Expected Ed25519');
  const next = Buffer.from(key.export({format:'jwk'}).x,'base64url').toString('hex');
  if (next === current) throw Error('Rotation requires a different key');
  checkPins(next,other);
  return next;
}

export async function rotatePin(file, otherFile, expected, pemFile) {
  const path = fileURLToPath(file);
  const current = (await readFile(path,'utf8')).trim();
  const next = rotatedPin(current,expected,await readFile(pemFile,'utf8'),(await readFile(otherFile,'utf8')).trim());
  const staging=await mkdtemp(join(dirname(path),'.rotation-'));
  try {
    const replacement=join(staging,'public.hex');
    await writeFile(replacement,next+'\n',{flag:'wx'});
    if ((await readFile(path,'utf8')).trim() !== current) throw Error('Pin changed during review');
    await rename(replacement,path);
  } finally { await rm(staging,{recursive:true,force:true}); }
}

function stableVersion(tag) {
  if (typeof tag !== 'string' || tag !== tag.trim()) return null;
  const fields = /^v(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/u.exec(tag);
  return fields && fields.slice(1).every(part => Number(part) <= 0xffffffff) ? fields : null;
}

export function bridgePin(tag, embedded, bridge, prior) {
  if (!bridge || bridge.tag !== tag) return embedded;
  const next = stableVersion(tag), old = stableVersion(bridge.previous);
  if (!next || !old || Object.keys(bridge).sort().join(',') !== 'previous,tag' || !valid(prior) ||
      !valid(embedded) || prior === embedded) throw Error('Invalid release key transition');
  const a = next.slice(1).map(BigInt), b = old.slice(1).map(BigInt);
  const differing = a.findIndex((n,i) => n !== b[i]);
  if (differing < 0 || a[differing] <= b[differing]) throw Error('Transition must advance the stable version');
  return prior;
}

export async function manifestPin(tag, embedded) {
  const root = fileURLToPath(new URL('../',import.meta.url));
  let bridge;
  try { bridge=JSON.parse(await readFile(join(root,'release/trust/transition.json'),'utf8')); }
  catch(error) { if (error.code === 'ENOENT') return embedded; throw error; }
  if (bridge.tag !== tag) return embedded;
  if (!stableVersion(tag) || !stableVersion(bridge.previous)) throw Error('A release key transition requires stable tags');
  const previous = `refs/tags/${bridge.previous}`;
  execFileSync('git',['merge-base','--is-ancestor',previous,'HEAD'],{cwd:root});
  const prior = execFileSync('git',['show',`${previous}:release/trust/update-public-key.hex`],{cwd:root,encoding:'utf8'}).trim();
  return bridgePin(tag,embedded,bridge,prior);
}
