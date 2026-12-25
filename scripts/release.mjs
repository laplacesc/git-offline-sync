import { createHash } from 'node:crypto';
import { createReadStream, copyFileSync, mkdirSync, readFileSync, readdirSync, statSync, writeFileSync } from 'node:fs';
import { basename, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { checkReleaseNotes } from './check-release-notes.mjs';
import { checkVersions, projectRoot } from './check-version.mjs';

export function assetNames(version) {
  return {
    full: `git-offline-sync_${version}_windows_amd64-setup-with-webview2.exe`,
    slim: `git-offline-sync_${version}_windows_amd64-setup-no-webview2.exe`,
    dmg: `git-offline-sync_${version}_darwin_universal.dmg`,
    mac: `git-offline-sync_${version}_darwin_universal.zip`,
  };
}

export function checksumsName(version) {
  return `git-offline-sync_${version}_checksums.txt`;
}

function nonemptyFile(path) {
  const stat = statSync(path);
  if (!stat.isFile() || stat.size === 0) throw new Error(`Missing or empty asset: ${path}`);
  return stat.size;
}

function singleFile(directory, suffix) {
  const files = readdirSync(directory).filter((name) => name.endsWith(suffix));
  if (files.length !== 1) throw new Error(`Expected exactly one ${suffix} in ${directory}, found ${files.length}`);
  return join(directory, files[0]);
}

// Normalize each matrix entry into a small, flat artifact with a known file set.
export function stageAssets(label, output, version, root = projectRoot) {
  const names = assetNames(version);
  let files;
  if (label === 'windows-with-webview2' || label === 'windows-no-webview2') {
    const source = singleFile(join(root, 'src-tauri/target/release/bundle/nsis'), '.exe');
    if (!basename(source).includes(`_${version}_x64`)) throw new Error(`Wrong installer version/architecture: ${source}`);
    const name = label === 'windows-with-webview2' ? names.full : names.slim;
    files = [[source, name]];
  } else if (label === 'macos-universal') {
    const bundle = join(root, 'src-tauri/target/universal-apple-darwin/release/bundle');
    const dmg = singleFile(join(bundle, 'dmg'), '.dmg');
    if (!basename(dmg).includes(`_${version}_universal`)) throw new Error(`Wrong installer version/architecture: ${dmg}`);
    const archive = singleFile(join(bundle, 'macos'), '.zip');
    files = [[dmg, names.dmg], [archive, names.mac]];
  } else {
    throw new Error(`Unknown build label: ${label}`);
  }
  for (const [source] of files) nonemptyFile(source);
  mkdirSync(output, { recursive: true });
  if (readdirSync(output).length) throw new Error(`Staging directory must be empty: ${output}`);
  for (const [source, name] of files) copyFileSync(source, join(output, name));
}

function requireReleaseNotes(notes, version) {
  const content = typeof notes === 'string' ? notes.trim() : '';
  checkReleaseNotes(content, `v${version}`);
  return content;
}

export function readReleaseNotes(version, root = projectRoot) {
  const path = join(root, 'docs/releases', `v${version}.md`);
  let notes;
  try {
    notes = readFileSync(path, 'utf8');
  } catch (error) {
    if (error.code === 'ENOENT') throw new Error(`Missing release notes: ${path}`);
    throw error;
  }
  return requireReleaseNotes(notes, version);
}

export function prepareAssets(directory, version, tag = `v${version}`) {
  if (tag !== `v${version}`) throw new Error('Release tag/version mismatch');
  const sums = checksumsName(version);
  const expected = Object.values(assetNames(version)).sort();
  const actual = readdirSync(directory).filter((name) => name !== sums).sort();
  if (JSON.stringify(actual) !== JSON.stringify(expected)) throw new Error('Unexpected or missing release assets');
  for (const name of expected) nonemptyFile(join(directory, name));
  // The in-app updater reads this file, in `sha256sum` format.
  writeFileSync(join(directory, sums), expected.map((name) =>
    `${createHash('sha256').update(readFileSync(join(directory, name))).digest('hex')}  ${name}\n`).join(''));
  return [...expected, sums].map((name) => ({ name, path: join(directory, name), size: nonemptyFile(join(directory, name)) }));
}

async function sha256(stream) {
  const hash = createHash('sha256');
  for await (const chunk of stream) hash.update(chunk);
  return hash.digest('hex');
}

// Dependency injection keeps release lifecycle tests entirely offline (no token).
export function githubClient(repository, token, fetcher = fetch) {
  if (!token) throw new Error('GH_TOKEN is required to publish');
  const base = `https://api.github.com/repos/${repository}`;
  return {
    async request(path, { method = 'GET', body, missing = false } = {}) {
      const response = await fetcher(`${base}${path}`, {
        method,
        headers: { Authorization: `Bearer ${token}`, Accept: 'application/vnd.github+json', 'X-GitHub-Api-Version': '2022-11-28', 'Content-Type': 'application/json' },
        ...(body === undefined ? {} : { body: JSON.stringify(body) }),
      });
      if (missing && response.status === 404) return null;
      if (!response.ok) throw new Error(`GitHub ${method} ${path}: ${response.status} ${await response.text()}`);
      return response.status === 204 ? null : response.json();
    },
    async upload(id, asset) {
      const response = await fetcher(`https://uploads.github.com/repos/${repository}/releases/${id}/assets?name=${encodeURIComponent(asset.name)}`, {
        method: 'POST', duplex: 'half', body: createReadStream(asset.path),
        headers: { Authorization: `Bearer ${token}`, Accept: 'application/vnd.github+json', 'Content-Type': 'application/octet-stream', 'Content-Length': String(asset.size), 'X-GitHub-Api-Version': '2022-11-28' },
      });
      if (!response.ok) throw new Error(`Upload ${asset.name}: ${response.status} ${await response.text()}`);
    },
    async digest(id) {
      const response = await fetcher(`${base}/releases/assets/${id}`, {
        headers: { Authorization: `Bearer ${token}`, Accept: 'application/octet-stream', 'X-GitHub-Api-Version': '2022-11-28' },
      });
      if (!response.ok || !response.body) throw new Error(`Download verification failed: ${id} (${response.status})`);
      return sha256(response.body);
    },
  };
}

function requireDraft(release, tag) {
  if (!release?.draft || release.tag_name !== tag) throw new Error(`Refusing to modify a public or mismatched release: ${tag}`);
}

export async function publishAssets(client, assets, tag, notes) {
  checkReleaseNotes(notes, tag);
  // sv-SE formats dates as YYYY-MM-DD.
  const title = `${tag} — ${new Intl.DateTimeFormat('sv-SE', { timeZone: 'Asia/Shanghai' }).format()}`;
  let release = await client.request(`/releases/tags/${encodeURIComponent(tag)}`, { missing: true });
  // GitHub documents the tag endpoint for published releases only. Discover
  // authenticated drafts through the paginated release list when it returns 404.
  if (!release) {
    for (let page = 1; ; page++) {
      const releases = await client.request(`/releases?per_page=100&page=${page}`);
      const matches = releases.filter((candidate) => candidate.tag_name === tag);
      if (matches.length > 1) throw new Error(`Multiple releases for ${tag}; refusing to choose`);
      if (matches.length) { release = matches[0]; break; }
      if (releases.length < 100) break;
    }
  }
  if (release) requireDraft(release, tag);
  else {
    // Do not let the release API create a tag at an unintended branch HEAD.
    await client.request(`/git/ref/tags/${encodeURIComponent(tag)}`);
    release = await client.request('/releases', {
      method: 'POST', body: { tag_name: tag, name: title, draft: true, prerelease: tag.includes('-'), make_latest: 'false', body: notes },
    });
    requireDraft(release, tag);
  }
  const path = `/releases/${release.id}`;
  const guard = async () => requireDraft(await client.request(path), tag);
  const existing = await client.request(`${path}/assets?per_page=100`);
  if (existing.some((asset) => !assets.some(({ name }) => name === asset.name))) throw new Error('Draft contains unexpected assets; refusing to delete them');
  // Re-runs may replace partial assets, but never touch an already public release.
  for (const asset of existing) {
    await guard();
    await client.request(`/releases/assets/${asset.id}`, { method: 'DELETE' });
  }
  for (const asset of assets) {
    await guard();
    await client.upload(release.id, asset);
  }
  await guard();
  const uploaded = await client.request(`${path}/assets?per_page=100`);
  if (uploaded.length !== assets.length) throw new Error('Uploaded asset count does not match');
  for (const asset of assets) {
    const remote = uploaded.filter(({ name }) => name === asset.name);
    if (remote.length !== 1 || remote[0].state !== 'uploaded' || remote[0].size !== asset.size) throw new Error(`Incomplete upload: ${asset.name}`);
    if (await client.digest(remote[0].id) !== await sha256(createReadStream(asset.path))) throw new Error(`Uploaded checksum mismatch: ${asset.name}`);
  }
  await guard();
  // This is the sole publication operation. Failed uploads/checks leave a draft,
  // so releases/latest cannot point at a release missing an asset or its checksums.
  await client.request(path, {
    method: 'PATCH', body: { name: title, draft: false, prerelease: tag.includes('-'), make_latest: tag.includes('-') ? 'false' : 'legacy', body: notes },
  });
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const [command, arg, output] = process.argv.slice(2);
  const tag = process.env.GITHUB_REF_TYPE === 'tag' ? process.env.GITHUB_REF_NAME : undefined;
  const version = checkVersions(projectRoot, tag);
  if (command === 'stage') stageAssets(arg, resolve(output), version);
  else if (command === 'preflight' || command === 'publish') {
    const assets = prepareAssets(resolve(arg), version, tag);
    const notes = readReleaseNotes(version);
    if (command === 'publish') {
      if (!tag) throw new Error('Publishing requires a version tag');
      await publishAssets(githubClient(process.env.GITHUB_REPOSITORY, process.env.GH_TOKEN), assets, tag, notes);
    }
    console.log(`${command}: verified ${assets.length} assets for v${version}`);
  } else throw new Error('Usage: release.mjs stage <label> <output> | preflight <directory> | publish <directory>');
}
