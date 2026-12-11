// Offline verification of install.sh / install.ps1 / minisign.pub supply-chain checks.
// Usage: node tools/check_install.cjs [--bin-dir DIR]
const assert = require('node:assert/strict');
const { execFileSync, spawnSync } = require('node:child_process');
const crypto = require('node:crypto');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { test } = require('node:test');

const root = path.resolve(__dirname, '..');
const installSh = path.join(root, 'install.sh');
const installPs1 = path.join(root, 'install.ps1');
const minisignPub = path.join(root, 'minisign.pub');

const binDirFlag = process.argv.indexOf('--bin-dir');
const candidateBinDirs = [
  binDirFlag >= 0 ? process.argv[binDirFlag + 1] : null,
  path.join(root, 'target/release'),
  path.join(os.homedir(), '.local/bin'),
].filter(Boolean);
const binDir = candidateBinDirs.find(
  (d) => fs.existsSync(path.join(d, 'ftx')) && fs.existsSync(path.join(d, 'ftx-materials'))
);

function runInstaller(args) {
  return spawnSync('bash', [installSh, ...args], { encoding: 'utf8' });
}

test('install.sh passes bash -n syntax check', () => {
  const r = spawnSync('bash', ['-n', installSh], { encoding: 'utf8' });
  assert.equal(r.status, 0, r.stderr);
});

test('pinned minisign public key matches across minisign.pub, install.sh, and install.ps1', () => {
  const pubLines = fs.readFileSync(minisignPub, 'utf8').trim().split(/\r?\n/);
  const pubKey = pubLines.at(-1).trim();
  const shMatch = fs.readFileSync(installSh, 'utf8').match(/^MINISIGN_PUBLIC_KEY="([^"]+)"/m);
  const psMatch = fs.readFileSync(installPs1, 'utf8').match(/^\$MinisignPublicKey = "([^"]+)"/m);
  assert.ok(pubKey.startsWith('RW'), `unexpected minisign.pub key: ${pubKey}`);
  assert.ok(shMatch, 'MINISIGN_PUBLIC_KEY missing from install.sh');
  assert.ok(psMatch, '$MinisignPublicKey missing from install.ps1');
  assert.equal(shMatch[1], pubKey);
  assert.equal(psMatch[1], pubKey);
});

test('--sig without --archive fails closed with usage exit code 2', () => {
  const r = runInstaller(['--sig', '/nonexistent/archive.minisig']);
  assert.equal(r.status, 2, r.stderr);
  assert.match(r.stderr, /--sig requires --archive/);
});

test('offline --archive verifies SHA-256, honors --require-signature, and rejects forged signatures', (t) => {
  if (!binDir) {
    t.skip('no compiled ftx + ftx-materials binaries found (pass --bin-dir DIR)');
    return;
  }
  const hasMinisign = spawnSync('minisign', ['-v'], { encoding: 'utf8' }).error == null;
  const work = fs.mkdtempSync(path.join(os.tmpdir(), 'ftx-install-check-'));
  const stage = path.join(work, 'stage');
  const dest = path.join(work, 'dest');
  fs.mkdirSync(stage, { recursive: true });
  fs.mkdirSync(dest, { recursive: true });
  fs.copyFileSync(path.join(binDir, 'ftx'), path.join(stage, 'ftx'));
  fs.copyFileSync(path.join(binDir, 'ftx-materials'), path.join(stage, 'ftx-materials'));
  fs.chmodSync(path.join(stage, 'ftx'), 0o755);
  fs.chmodSync(path.join(stage, 'ftx-materials'), 0o755);

  const archive = path.join(work, 'ftx-local.tar.xz');
  execFileSync('tar', ['-cJf', archive, '-C', stage, 'ftx', 'ftx-materials']);
  const sha = crypto.createHash('sha256').update(fs.readFileSync(archive)).digest('hex');
  const sums = path.join(work, 'SHA256SUMS');
  const badSums = path.join(work, 'SHA256SUMS.bad');
  fs.writeFileSync(sums, `${sha}  ftx-local.tar.xz\n`);
  fs.writeFileSync(badSums, `${'0'.repeat(64)}  ftx-local.tar.xz\n`);

  // 1. Valid offline install + smoke test
  const okRes = runInstaller(['--archive', archive, '--sums', sums, '--dest', dest, '--force']);
  assert.equal(okRes.status, 0, `${okRes.stdout}\n${okRes.stderr}`);
  assert.ok(fs.existsSync(path.join(dest, 'ftx')));
  assert.ok(fs.existsSync(path.join(dest, 'ftx-materials')));

  // 2. Tampered checksum fails closed
  const badSumRes = runInstaller([
    '--archive', archive, '--sums', badSums, '--dest', dest, '--force', '--dry-run',
  ]);
  assert.notEqual(badSumRes.status, 0);
  assert.match(badSumRes.stderr, /SHA-256 mismatch/);

  // 3. --require-signature without .minisig fails closed
  const missingSigRes = runInstaller([
    '--archive', archive, '--sums', sums, '--require-signature', '--dest', dest, '--force', '--dry-run',
  ]);
  assert.notEqual(missingSigRes.status, 0);
  assert.match(missingSigRes.stderr, /no minisign signature/);

  if (hasMinisign) {
    const fakeSig = path.join(work, 'fake.minisig');
    fs.writeFileSync(
      fakeSig,
      `untrusted comment: fake\nRWQ${'A'.repeat(85)}\ntrusted comment: fake\n${'A'.repeat(86)}==\n`
    );

    // 4. Explicit forged --sig fails closed
    const badExplicit = runInstaller([
      '--archive', archive, '--sums', sums, '--sig', fakeSig, '--dest', dest, '--force', '--dry-run',
    ]);
    assert.notEqual(badExplicit.status, 0);
    assert.match(badExplicit.stderr, /minisign signature check failed/);

    // 5. Forged sidecar .minisig fails closed even without --require-signature
    const sidecarArchive = path.join(work, 'ftx-sidecar.tar.xz');
    fs.copyFileSync(archive, sidecarArchive);
    fs.copyFileSync(fakeSig, `${sidecarArchive}.minisig`);
    const sidecarSums = path.join(work, 'SHA256SUMS.sidecar');
    fs.writeFileSync(sidecarSums, `${sha}  ftx-sidecar.tar.xz\n`);
    const badSidecar = runInstaller([
      '--archive', sidecarArchive, '--sums', sidecarSums, '--dest', dest, '--force', '--dry-run',
    ]);
    assert.notEqual(badSidecar.status, 0);
    assert.match(badSidecar.stderr, /minisign signature check failed/);
  }
});
