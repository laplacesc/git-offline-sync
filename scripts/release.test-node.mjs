import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { runBuild } from './build.mjs';
import { createHash } from 'node:crypto';
import { mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import test from 'node:test';
import { checkVersions, projectRoot } from './check-version.mjs';
import { assetNames, checksumsName, githubClient, prepareAssets, publishAssets, readReleaseNotes, stageAssets } from './release.mjs';

const version = '2.0.3';
const tag = `v${version}`;
const repository = 'example/git-offline-sync';
const notesFor = (v) => `# v${v} — 2026-01-02\n\n## 修复\n- 显示完整更新说明。\n- 保留 \`Markdown\` 与中文。\n\n## 贡献者\n感谢 @laplacesc 的贡献。`;
const notes = notesFor(version);

function temporary(t) {
  const dir = mkdtempSync(join(tmpdir(), 'release-test-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  return dir;
}

function write(path, content) {
  mkdirSync(dirname(path), { recursive: true });
  writeFileSync(path, content);
}

function fixture(t, v = version) {
  const dir = temporary(t);
  const names = assetNames(v);
  for (const name of Object.values(names)) write(join(dir, name), `fixture ${name}`);
  return dir;
}

function apiMock(assets, { existing = null, failUpload = false, corrupt = false, extra = false, publishDuringUpload = false, hideDraft = false, partial = false } = {}) {
  const events = [];
  let release = existing;
  let remote = extra ? [{ id: 99, name: 'do-not-delete.txt' }] : partial ? [{ id: 99, name: assets[0].name }] : [];
  let nextId = 1;
  const content = new Map();
  return {
    events,
    async request(path, options = {}) {
      const method = options.method ?? 'GET';
      events.push({ method, path, body: options.body });
      if (path.startsWith('/releases/tags/')) return hideDraft ? null : release;
      if (path.startsWith('/releases?')) return release ? [release] : [];
      if (path.startsWith('/git/ref/tags/')) return { ref: tag };
      if (method === 'POST' && path === '/releases') {
        release = { id: 7, draft: true, tag_name: options.body.tag_name };
        return release;
      }
      if (path.endsWith('/assets?per_page=100')) return remote;
      if (method === 'DELETE') { remote = remote.filter(({ id }) => !path.endsWith(`/${id}`)); return null; }
      if (method === 'PATCH') { release = { ...release, ...options.body }; return release; }
      if (path === '/releases/7') return release;
      throw new Error(`Unexpected API call ${method} ${path}`);
    },
    async upload(id, asset) {
      events.push({ method: 'UPLOAD', name: asset.name });
      if (failUpload) throw new Error('upload interrupted');
      const assetId = nextId++;
      remote.push({ id: assetId, name: asset.name, size: asset.size, state: 'uploaded' });
      content.set(assetId, readFileSync(asset.path));
      if (publishDuringUpload) release.draft = false;
    },
    async digest(id) {
      events.push({ method: 'DIGEST', id });
      return corrupt ? 'wrong digest' : createHash('sha256').update(content.get(id)).digest('hex');
    },
  };
}

test('build driver preserves Cargo separator in a real child process without a shell', (t) => {
  const probe = join(temporary(t), 'argv probe.cjs');
  write(probe, 'process.stdout.write(JSON.stringify(process.argv.slice(2)));');
  for (const extra of [[], ['--config', 'src-tauri/tauri.windows-slim.conf.json'], ['--target', 'universal-apple-darwin']]) {
    const options = ['--ci', '--config', 'src-tauri/tauri.release.conf.json', ...extra];
    let received;
    const status = runBuild(options, (command, args, spawnOptions) => {
      assert.equal(command, process.execPath);
      assert.match(args[0], /[\\/]@tauri-apps[\\/]cli[\\/]tauri\.js$/);
      assert.equal(spawnOptions.shell, false);
      assert.equal(spawnOptions.stdio, 'inherit');
      const result = spawnSync(command, [probe, ...args.slice(1)], { ...spawnOptions, stdio: 'pipe', encoding: 'utf8' });
      assert.equal(result.status, 0, result.stderr);
      received = JSON.parse(result.stdout);
      return result;
    });
    assert.equal(status, 0);
    assert.deepEqual(received, ['build', ...options, '--', '--locked']);
  }
});

test('build driver propagates failures instead of reporting success', () => {
  assert.equal(runBuild([], () => ({ status: 17 })), 17);
  assert.throws(() => runBuild([], () => ({ error: new Error('spawn failed') })), /spawn failed/);
  assert.throws(() => runBuild([], () => ({ status: null, signal: 'SIGTERM' })), /SIGTERM/);
});

test('versions include package, Cargo, Tauri and optional exact tag', (t) => {
  const dir = temporary(t);
  write(join(dir, 'package.json'), JSON.stringify({ version }));
  write(join(dir, 'src-tauri/tauri.conf.json'), JSON.stringify({ version }));
  write(join(dir, 'src-tauri/Cargo.toml'), `[package]\nname = "fixture"\nversion = "${version}"\n\n[dependencies]\nversion = "9.0.0"\n`);
  assert.equal(checkVersions(dir), version);
  assert.equal(checkVersions(dir, tag), version);
  assert.throws(() => checkVersions(dir, 'v2.0.2'), /Tag/);
  assert.throws(() => checkVersions(dir, version), /Tag/);
  write(join(dir, 'package.json'), JSON.stringify({ version: '2.0.4' }));
  assert.throws(() => checkVersions(dir), /Version mismatch/);
  write(join(dir, 'package.json'), JSON.stringify({ version }));
  write(join(dir, 'src-tauri/tauri.conf.json'), JSON.stringify({ version: '2.0.4' }));
  assert.throws(() => checkVersions(dir), /Version mismatch/);
});

test('preflight lists every installer in the checksums file and can be retried', (t) => {
  const dir = fixture(t);
  const assets = prepareAssets(dir, version, tag);
  assert.deepEqual(assets.map(({ name }) => name), [...Object.values(assetNames(version)).sort(), checksumsName(version)]);
  const sums = readFileSync(join(dir, checksumsName(version)), 'utf8').trimEnd().split('\n');
  assert.deepEqual(sums, assets.slice(0, -1)
    .map(({ name, path }) => `${createHash('sha256').update(readFileSync(path)).digest('hex')}  ${name}`));
  assert.equal(prepareAssets(dir, version).length, assets.length);
});

test('asset names match what the in-app updater looks for', () => {
  const updater = readFileSync(join(projectRoot, 'src-tauri/src/core/update.rs'), 'utf8');
  const names = assetNames(version);
  for (const name of [names.mac, names.slim, checksumsName(version)]) {
    assert.ok(updater.includes(`"${name.replace(`git-offline-sync_${version}_`, '')}"`), name);
  }
});

test('release notes come from the matching version file and are required', (t) => {
  const root = temporary(t);
  const path = join(root, `docs/releases/${tag}.md`);
  assert.throws(() => readReleaseNotes(version, root), /release notes/i);
  write(path, `\n${notes}\n`);
  assert.equal(readReleaseNotes(version, root), notes);
  for (const content of ['', ' \n ', `GitOfflineSync ${version}`, `# ${tag}`, notesFor('9.9.9'), notes.replace(' — 2026-01-02', ''),
    notes.replace('## 修复', '## 下载'), notes.replace('感谢 @laplacesc 的贡献。', ''), notes.replace('## 修复', '## 贡献者\nx\n\n## 修复')]) {
    write(path, content);
    assert.throws(() => readReleaseNotes(version, root), /release notes/i);
  }
});

test('current version has checked-in release notes', () => {
  assert.doesNotThrow(() => readReleaseNotes(checkVersions()));
});

test('preflight rejects missing, empty and unexpected assets and a tag mismatch', (t) => {
  for (const fault of ['missing', 'empty', 'unexpected']) {
    const dir = fixture(t);
    const name = assetNames(version).slim;
    if (fault === 'missing') rmSync(join(dir, name));
    if (fault === 'empty') write(join(dir, name), '');
    if (fault === 'unexpected') write(join(dir, 'old.exe'), 'stale');
    assert.throws(() => prepareAssets(dir, version), /asset/i, fault);
  }
  assert.throws(() => prepareAssets(fixture(t), version, 'v1.0.0'), /tag\/version/);
});

test('stage requires exactly one correctly versioned installer', (t) => {
  const root = temporary(t);
  const source = join(root, `src-tauri/target/release/bundle/nsis/GitOfflineSync_${version}_x64-setup.exe`);
  write(source, 'installer');
  stageAssets('windows-no-webview2', join(root, 'out'), version, root);
  assert.equal(readFileSync(join(root, 'out', assetNames(version).slim), 'utf8'), 'installer');
  assert.throws(() => stageAssets('windows-no-webview2', join(root, 'out'), version, root), /empty/);
  write(join(dirname(source), 'duplicate.exe'), 'installer');
  assert.throws(() => stageAssets('windows-no-webview2', join(root, 'out2'), version, root), /exactly one/);
});

test('macOS staging requires dmg and updater archive', (t) => {
  const root = temporary(t);
  const bundle = join(root, 'src-tauri/target/universal-apple-darwin/release/bundle');
  write(join(bundle, `dmg/GitOfflineSync_${version}_universal.dmg`), 'dmg');
  mkdirSync(join(bundle, 'macos'));
  assert.throws(() => stageAssets('macos-universal', join(root, 'out'), version, root));
  write(join(bundle, 'macos/GitOfflineSync.zip'), 'archive');
  stageAssets('macos-universal', join(root, 'out'), version, root);
  assert.equal(readFileSync(join(root, 'out', assetNames(version).mac), 'utf8'), 'archive');
});

test('publication is the last operation, after every downloaded checksum is verified', async (t) => {
  const assets = prepareAssets(fixture(t), version);
  const client = apiMock(assets);
  await publishAssets(client, assets, tag, notes);
  const create = client.events.find(({ method }) => method === 'POST');
  assert.equal(create.body.draft, true);
  assert.equal(create.body.make_latest, 'false');
  assert.equal(create.body.name, `${tag} — 2026-01-02`);
  assert.equal(create.body.body, notes);
  assert.equal(create.body.generate_release_notes, undefined);
  assert.equal(client.events.filter(({ method }) => method === 'UPLOAD').length, assets.length);
  assert.equal(client.events.filter(({ method }) => method === 'DIGEST').length, assets.length);
  assert.deepEqual(client.events.at(-1), { method: 'PATCH', path: '/releases/7', body: { name: `${tag} — 2026-01-02`, draft: false, prerelease: false, make_latest: 'legacy', body: notes } });
});

test('existing public releases are never mutated or reset to draft', async (t) => {
  const assets = prepareAssets(fixture(t), version);
  const client = apiMock(assets, { existing: { id: 7, draft: false, tag_name: tag } });
  await assert.rejects(publishAssets(client, assets, tag, notes), /Refusing/);
  assert.equal(client.events.length, 1);
});

test('partial upload and checksum failures leave a draft, never publish', async (t) => {
  const assets = prepareAssets(fixture(t), version);
  for (const failure of [{ failUpload: true }, { corrupt: true }, { publishDuringUpload: true }, { extra: true }]) {
    const client = apiMock(assets, failure);
    await assert.rejects(publishAssets(client, assets, tag, notes));
    assert.equal(client.events.some(({ method }) => method === 'PATCH'), false);
    assert.equal(client.events.some(({ method }) => method === 'DELETE'), false);
  }
});

test('draft retries do not recreate the release, prereleases cannot become latest', async (t) => {
  const preVersion = '2.0.4-beta.1';
  const preTag = `v${preVersion}`;
  const assets = prepareAssets(fixture(t, preVersion), preVersion);
  const client = apiMock(assets, { existing: { id: 7, draft: true, tag_name: preTag }, hideDraft: true, partial: true });
  await publishAssets(client, assets, preTag, notesFor(preVersion));
  assert.equal(client.events.some(({ method }) => method === 'POST'), false);
  assert.equal(client.events.filter(({ method }) => method === 'DELETE').length, 1);
  assert.equal(client.events.at(-1).body.make_latest, 'false');
  assert.equal(client.events.at(-1).body.prerelease, true);
  assert.equal(client.events.at(-1).body.body, notesFor(preVersion));
});

test('only HTTP 404 is absence; permission/network/server errors must not create a release', async () => {
  for (const status of [401, 403, 429, 500]) {
    const client = githubClient(repository, 'test-only-token', async () => new Response('failure', { status }));
    await assert.rejects(client.request('/releases/tags/v1.0.0', { missing: true }), new RegExp(String(status)));
  }
  const client = githubClient(repository, 'test-only-token', async () => new Response('', { status: 404 }));
  assert.equal(await client.request('/releases/tags/v1.0.0', { missing: true }), null);
  assert.throws(() => githubClient(repository, ''), /GH_TOKEN/);
});
