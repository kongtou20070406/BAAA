import { readFile, writeFile, stat } from 'node:fs/promises';
import path from 'node:path';
import { pathToFileURL } from 'node:url';

export async function releaseManifest(directory, version, notes = '') {
  if (!/^\d+\.\d+\.\d+$/.test(version)) throw new Error('发布版本必须是 X.Y.Z');
  const name = `BAAA_${version}_x64-setup.exe`;
  const file = path.join(directory, name);
  if (!(await stat(file)).size) throw new Error(`安装包为空：${name}`);
  const signature = (await readFile(`${file}.sig`, 'utf8')).trim();
  if (!signature || !/^[A-Za-z0-9+/=\r\n]+$/.test(signature)) throw new Error(`无效签名：${name}`);
  const comment = Buffer.from(signature, 'base64').toString('utf8')
    .split(/\r?\n/).find(line => line.startsWith('trusted comment: '));
  const fields = comment?.slice('trusted comment: '.length).split('\t');
  if (!fields?.includes(`file:${name}`) || !fields.includes(`version:${version}`)) {
    throw new Error(`签名中的安装包或版本与更新清单不符：${name}`);
  }
  const installer = { signature, url: `https://github.com/kongtou20070406/BAAA/releases/download/v${version}/${name}` };
  // 已安装的旧客户端仍会按原 target 查询更新。
  const platforms = { 'windows-x86_64': installer, 'windows-x86_64-full': installer, 'windows-x86_64-lite': installer };
  return { version, notes, pub_date: new Date().toISOString(), platforms };
}

if (process.argv[1] && import.meta.url === pathToFileURL(path.resolve(process.argv[1])).href) {
  const [directory, version, notesFile] = process.argv.slice(2);
  const notes = notesFile ? await readFile(notesFile, 'utf8') : `BAAA ${version}：详见 Release 说明。`;
  const manifest = await releaseManifest(directory, version, notes);
  await writeFile(path.join(directory, 'latest.json'), JSON.stringify(manifest, null, 2) + '\n');
}
