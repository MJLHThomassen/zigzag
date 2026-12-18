# ZigZag Embroidery on the Microsoft Store

The [Microsoft Store workflow](../../.github/workflows/microsoft-store.yml) updates
the x64 EXE in the [ZigZag draft](https://partner.microsoft.com/en-us/dashboard/win32apps/48dbefa8-b0d9-4d29-90ef-276ce55f998f/overview).
After a successful Windows release, a read-only Windows runner checks the
signed installer using the Store's exact switches and reports the installed
app entry and uninstall result in the Actions summary. This works before
the first Store publication. With staging enabled, automatic runs stop
at a draft. Submitting a draft sends **all pending changes**
to Microsoft for certification, including edits made in Partner Center.

## First release

1. Set up a dedicated public R2 bucket named `zigzag-releases` with the
   [custom domain](https://developers.cloudflare.com/r2/buckets/public-buckets/)
   `downloads.zigzag.diy`. Keep private assets out of this bucket.
2. Copy the signed EXE from the published Windows release to
   `windows/vX.Y.Z/ZigZag-X.Y.Z-x86_64-windows-setup.exe`. Verify a direct HTTPS
   GET returns 200 and matches the release SHA-256. Keep each
   [versioned URL](https://learn.microsoft.com/en-us/windows/apps/publish/publish-your-app/msi/app-package-requirements)
   permanently associated with the same bytes. Any rebuild needs a new version.
3. Use the HTTPS URL in Partner Center. Keep the installer parameters
   `/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /SP- /CURRENTUSER`, validate the
   installer, review the listing and ratings, then complete the
   [initial submission](https://learn.microsoft.com/en-us/windows/apps/publish/msstore-dev-cli/overview-exe)
   in Partner Center. Wait for the first Store release to go live before enabling updates.

## Configure updates once

- Merge the workflow, `store.mjs` and `store.test.mjs` to `main`.
  Create a GitHub environment named `microsoft-store` for `simpsoka/zigzag`,
  restrict deployment branches to `main` and protect workflow changes. For
  independent approval of every run, configure required reviewers on the
  environment. This also pauses automatic staging for review.
- Register a dedicated Microsoft Entra application and associate it with
  the publisher account using the Manager role required by the
  [Win32 submission API](https://learn.microsoft.com/en-us/windows/apps/publish/store-submission-api).
  This grants broad publisher access. Keep it separate from code signing.
  Set up [GitHub federation](https://learn.microsoft.com/en-us/entra/workload-id/workload-identity-federation-create-trust?pivots=identity-wif-app-reg-github-actions)
  for the `microsoft-store` environment, issuer `https://token.actions.githubusercontent.com`
  and audience `api://AzureADTokenExchange`. Match GitHub's exact subject,
  including numeric owner and repository IDs where present. See the Windows
  signing example in [RELEASE.md](../../RELEASE.md). No Entra secret is needed.
- In the environment, set variables `MSSTORE_TENANT_ID`, `MSSTORE_CLIENT_ID`,
  `MSSTORE_SELLER_ID` (numeric Partner Center seller ID) and `R2_ACCOUNT_ID`
  (Cloudflare account ID). Store the S3 access key ID and secret as
  `R2_ACCESS_KEY_ID` and `R2_SECRET_ACCESS_KEY`. Use an
  [Object Read & Write key](https://developers.cloudflare.com/r2/api/tokens/)
  scoped only to `zigzag-releases`.
- In GitHub Actions, run **Microsoft Store** from `main` with the latest
  stable tag in `check` mode. A read-only Windows job checks the release
  digest and signature, installs with the exact Store switches, verifies
  one new Programs and Features entry, and uninstalls. Publishing runs
  on a separate runner with access to the environment. Set the
  **repository** variable `MSSTORE_ENABLED` to `true` when ready to stage
  releases. Remove it to disable both staging and submission.

## Release updates

1. A successful **Windows release** for the latest published stable release
   triggers `stage`. Manual Windows builds do not trigger it. For a retry,
   dispatch **Microsoft Store** from `main` in `stage` mode with the latest tag.
   The workflow checks the signer, [prevents overwrites](https://developers.cloudflare.com/r2/api/s3/conditional-operations/),
   verifies the public download hash, updates only the package URL and checks
   package processing. If the draft already has that URL, check its validation
   status in Partner Center.
2. Inspect the full draft in Partner Center. Check package validation, listing,
   age ratings, availability, and certification notes. Avoid simultaneous edits.
3. To request certification, dispatch **Microsoft Store** from `main` in
   `submit` mode with that same tag. The workflow checks the staged URL and
   returns Microsoft's submission ID. Follow certification in Partner Center.
   Check for an existing submission before retrying an interrupted run.

Run `node --test packaging/windows/store.test.mjs` locally with Node 22 or
later. Tests use simulated Store responses and make no network calls.
