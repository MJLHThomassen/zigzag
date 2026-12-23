import test from 'node:test';
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { installerUrl, verifyDownload, storeClient, updateDraft } from './store.mjs';

const tag = 'v0.1.27';
const url = installerUrl(tag);
const old = installerUrl('v0.1.26');
const ready = { isReady: true, ongoingSubmissionId: '' };
const pkg = { packageId: 'pkg1', architectures: ['X64'], packageType: 'exe', packageUrl: old };
const noWait = async () => {};

function fixture(...results) {
  const calls = [];
  const request = storeClient('test-token', '123', async (url, { headers, method, body }) => {
    assert.equal(headers['X-Seller-Account-Id'], '123');
    assert.equal(headers.Authorization, 'Bearer test-token');
    const prefix = 'https://api.store.microsoft.com/submission/v1/product/48dbefa8-b0d9-4d29-90ef-276ce55f998f';
    assert.ok(url.startsWith(prefix + '/'));
    calls.push([method, url.slice(prefix.length), body && JSON.parse(body)]);
    assert.ok(results.length, 'Unexpected call to Partner Center');
    const result = results.shift();
    return Response.json({ isSuccess: result !== null, responseData: result });
  });
  return { calls, request };
}

test('only stable tags resolve to versioned x64 EXE URLs', () => {
  assert.equal(url, 'https://downloads.zigzag.diy/windows/v0.1.27/ZigZag-0.1.27-x86_64-windows-setup.exe');
  for (const invalid of ['v1.2.0-rc1', 'latest', 'v2.3.0/../../', 'v0.1.026', '']) {
    assert.throws(() => installerUrl(invalid));
  }
});

test('requires direct HTTP 200 and the signed release digest', async () => {
  const hash = createHash('sha256').update('signed').digest('hex');
  await verifyDownload(tag, hash, async (destination, options) => {
    assert.equal(destination, url);
    assert.equal(options.redirect, 'error');
    return new Response('signed');
  });
  await assert.rejects(verifyDownload(tag, hash, async () => new Response('other')), /differs/);
  await assert.rejects(verifyDownload(tag, hash, async () => Response.redirect(url)), /302/);
});

test('staging patches only the existing URL, commits, polls and reads back without submitting', async () => {
  const { request, calls } = fixture(ready, { packages: [pkg] }, {}, {}, { isReady: false }, ready,
    { packages: [{ ...pkg, packageUrl: url }] });
  assert.match(await updateDraft('stage', tag, request, noWait), /Staged/);
  assert.deepEqual(calls.filter(([method]) => method !== 'GET'), [
    ['PATCH', '/packages/pkg1', { packageUrl: url }],
    ['POST', '/packages/commit', undefined],
  ]);
  assert.equal(calls.length, 7);
});

test('already staged release is idempotent and versions compare numerically', async () => {
  const { request, calls } = fixture(ready, { packages: [pkg] });
  await updateDraft('stage', 'v0.1.26', request, noWait);
  assert.equal(calls.length, 2);
  const older = fixture(ready, { packages: [pkg] });
  await assert.rejects(updateDraft('stage', 'v0.1.9', older.request, noWait), /downgrade/);
});

test('incomplete, busy, ambiguous and unexpected drafts never trigger a write', async () => {
  for (const responses of [[null], [{ isReady: false }], [{ ...ready, ongoingSubmissionId: 'busy' }],
    [ready, { packages: [] }], [ready, { packages: [pkg, pkg] }],
    [ready, { packages: [{ ...pkg, architectures: ['Arm64'] }] }],
    [ready, { packages: [{ ...pkg, packageUrl: 'https://example.com/setup.exe' }] }]]) {
    const { request, calls } = fixture(...responses);
    await assert.rejects(updateDraft('stage', tag, request, noWait));
    assert.ok(calls.every(([method]) => method === 'GET'));
  }
});

test('failed commits, timeouts and stale readback fail closed', async () => {
  for (const results of [[null], [{}, ...Array(40).fill({ isReady: false })], [{}, ready, { packages: [pkg] }]]) {
    const { request, calls } = fixture(ready, { packages: [pkg] }, {}, ...results);
    await assert.rejects(updateDraft('stage', tag, request, noWait), /failed|timed out|Unexpected URL/);
    assert.ok(!calls.some(([, path]) => path === '/submit'));
  }
});

test('manual submit requires the exact staged package and a returned submission ID', async () => {
  const mismatch = fixture(ready, { packages: [pkg] });
  await assert.rejects(updateDraft('submit', tag, mismatch.request), /Stage and review/);
  const staged = { packages: [{ ...pkg, packageUrl: url }] };
  const missing = fixture(ready, staged, {});
  await assert.rejects(updateDraft('submit', tag, missing.request), /Check the submission/);
  const { request, calls } = fixture(ready, staged, { submissionId: 'accepted' });
  assert.match(await updateDraft('submit', tag, request), /accepted/);
  assert.deepEqual(calls[2], ['POST', '/submit', undefined]);
});
