import { createHash } from 'node:crypto';
import { setTimeout as wait } from 'node:timers/promises';
import { pathToFileURL } from 'node:url';

const product = '48dbefa8-b0d9-4d29-90ef-276ce55f998f';
const api = `https://api.store.microsoft.com/submission/v1/product/${product}`;
const cdn = 'https://downloads.zigzag.diy/windows/';
const tagPattern = /^v(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/;

export function installerUrl(tag) {
  if (!tagPattern.test(tag)) throw Error('Expected a stable vX.Y.Z tag.');
  return `${cdn}${tag}/ZigZag-${tag.slice(1)}-x86_64-windows-setup.exe`;
}

export async function verifyDownload(tag, sha256, get = fetch) {
  if (!/^[a-f0-9]{64}$/.test(sha256)) throw Error('Missing release SHA-256.');
  const response = await get(installerUrl(tag), {
    redirect: 'error', signal: AbortSignal.timeout(120_000),
  });
  if (response.status !== 200) throw Error(`Direct download HTTP ${response.status}`);
  const hash = createHash('sha256');
  for await (const chunk of response.body) hash.update(chunk);
  if (hash.digest('hex') !== sha256) throw Error('Hosted EXE differs from the signed release.');
}

async function getToken(env) {
  const { MSSTORE_TENANT_ID: tenant, MSSTORE_CLIENT_ID: client } = env;
  if (![tenant, client].every(v => /^[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}$/i.test(v))) {
    throw Error('Set the Microsoft Store tenant and application IDs.');
  }
  const url = new URL(env.ACTIONS_ID_TOKEN_REQUEST_URL);
  url.searchParams.set('audience', 'api://AzureADTokenExchange');
  const oidc = await fetch(url, {
    headers: { Authorization: `Bearer ${env.ACTIONS_ID_TOKEN_REQUEST_TOKEN}` },
    redirect: 'error', signal: AbortSignal.timeout(30_000),
  });
  if (!oidc.ok) throw Error(`GitHub OIDC HTTP ${oidc.status}`);
  const { value } = await oidc.json();
  if (!value) throw Error('No GitHub identity token.');
  const result = await fetch(`https://login.microsoftonline.com/${tenant}/oauth2/v2.0/token`, {
    method: 'POST', redirect: 'error', signal: AbortSignal.timeout(30_000),
    body: new URLSearchParams({
      client_id: client, scope: 'https://api.store.microsoft.com/.default',
      grant_type: 'client_credentials', client_assertion: value,
      client_assertion_type: 'urn:ietf:params:oauth:client-assertion-type:jwt-bearer',
    }),
  });
  if (!result.ok) throw Error(`Entra token exchange HTTP ${result.status}. Check the federated credential.`);
  const { access_token } = await result.json();
  if (!access_token) throw Error('Missing Store access token.');
  return access_token;
}

export function storeClient(token, seller, send = fetch) {
  if (!/^\d+$/.test(seller)) throw Error('Set the numeric Partner Center seller ID.');
  return async (path, method = 'GET', body) => {
    const response = await send(api + path, {
      method, redirect: 'error', signal: AbortSignal.timeout(60_000),
      headers: {
        Authorization: `Bearer ${token}`, 'X-Seller-Account-Id': seller,
        'Content-Type': 'application/json',
      },
      body: JSON.stringify(body),
    });
    const id = response.headers.get('X-Correlation-ID');
    if (!response.ok) throw Error(`${method} ${path} HTTP ${response.status} (${id})`);
    const { isSuccess, responseData, errors } = await response.json();
    if (isSuccess !== true) {
      const codes = errors?.map(e => e.code).join(', ');
      throw Error(`Partner Center ${path} failed (${id}) ${codes || ''}`);
    }
    if (responseData?.ongoingSubmissionId) throw Error('An existing submission is in progress.');
    return responseData;
  };
}

async function readPackage(request) {
  const { packages } = await request('/packages');
  const p = packages?.[0];
  if (packages?.length !== 1 || !p?.packageId || p.packageType?.toLowerCase() !== 'exe' ||
      p.architectures?.length !== 1 || p.architectures[0].toUpperCase() !== 'X64') {
    throw Error('Expected exactly one existing x64 EXE package. Review Partner Center.');
  }
  return p;
}

export async function updateDraft(mode, tag, request, pause = wait) {
  const packageUrl = installerUrl(tag);
  if (!(await request('/status')).isReady) throw Error('Partner Center is not ready.');
  const current = await readPackage(request);
  if (mode === 'submit') {
    if (current.packageUrl !== packageUrl) throw Error('Stage and review this release before submitting.');
    const { submissionId } = await request('/submit', 'POST');
    if (!submissionId) throw Error('Check the submission status in Partner Center before retrying.');
    return `Submitted ${tag} for certification (${submissionId}).`;
  }
  if (mode !== 'stage') throw Error('Expected stage or submit.');
  if (current.packageUrl === packageUrl) return `Draft already points to ${tag}.`;

  const oldTag = current.packageUrl?.split('/').at(-2);
  if (!tagPattern.test(oldTag) || current.packageUrl !== installerUrl(oldTag)) {
    throw Error('Unrecognized installer URL. Review the draft in Partner Center.');
  }
  const parts = t => t.slice(1).split('.').map(BigInt);
  const [previous, next] = [parts(oldTag), parts(tag)];
  const difference = next.findIndex((n, i) => n !== previous[i]);
  if (difference < 0 || next[difference] < previous[difference]) throw Error('Refusing a downgrade.');

  // PATCH preserves language, silent installation and exit code settings.
  await request(`/packages/${encodeURIComponent(current.packageId)}`, 'PATCH', { packageUrl });
  await request('/packages/commit', 'POST');
  for (let i = 0; i < 40; ++i) {
    await pause(10_000);
    if (!(await request('/status')).isReady) continue;
    if ((await readPackage(request)).packageUrl !== packageUrl) throw Error('Unexpected URL after commit.');
    return `Staged ${tag}. Review the entire draft in Partner Center before submitting.`;
  }
  throw Error('Package processing timed out. Check Partner Center before retrying.');
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const env = process.env;
  if (env.MODE === 'submit' && env.GITHUB_EVENT_NAME !== 'workflow_dispatch') {
    throw Error('Submitting requires a manual workflow run.');
  }
  await verifyDownload(env.TAG, env.INSTALLER_SHA256);
  const request = storeClient(await getToken(env), env.MSSTORE_SELLER_ID);
  console.log(await updateDraft(env.MODE, env.TAG, request));
}
