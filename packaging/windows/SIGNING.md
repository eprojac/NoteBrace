# Preparing a signed Windows release

The helpers here do not sign or publish anything. The existing Docker release
still builds and tests the Windows programs with MinGW-w64. Use the helper only
after the repo owner provisions a Public Trust Artifact Signing profile and a
GitHub Actions environment named `windows-signing` with required approval and
restricted deployment. Protect the trusted workflow on the default branch and
creation of the release tags. A Public Trust profile uses the verified publisher
identity; do not use a test or private-trust profile for a public release.

## Prepare the original artifact

1. From the trusted default-branch checkout, run
   `python3 packaging/windows/release-provenance.py --tag v<version> --run-id <id>`.
   This verifies the official repository, workflow, push event, tag commit,
   successful completed run, and one unexpired `packages-windows` artifact
   belonging to that run and commit. It outputs the artifact ID, size, and
   GitHub-supplied SHA-256. It accepts an Actions read-only `GH_TOKEN` as an
   environment variable, never as a command-line argument.
2. Download the exact artifact ID with read-only Actions credentials from the
   same repository. Verify the archive's byte size and SHA-256 **before**
   extraction. Retain the inner `NoteBrace-<version>-windows-x64.zip` and its
   computed SHA-256. Extract only its two expected executable payloads into a
   new signing directory. Do not use the unsigned setup for a signed release.
3. On a clean x64 Windows Actions runner, use protected `windows-signing` with
   only `contents: read` and `id-token: write` (aside from artifact read access as
   needed). Use [Azure Login OIDC](https://docs.github.com/en/actions/how-tos/secure-your-work/security-harden-deployments/oidc-in-azure)
   and the [Azure Artifact Signing action](https://github.com/Azure/artifact-signing-action),
   each pinned to a verified full commit. Scope the Azure federated identity to
   that environment of this repository and grant only **Artifact Signing
   Certificate Profile Signer**, scoped to the one certificate profile. Supply
   the tenant/client/subscription IDs, regional endpoint, account, profile, and
   expected publisher from approved configuration, not from a workflow
   parameter or artifact. No access token, PFX, or client secret is required.

   Sign only the exact app and CLI paths, with SHA-256 file and timestamp
   digests and the RFC 3161 endpoint `http://timestamp.acs.microsoft.com`.
   Do not run an executable, installer, or arbitrary script from an input
   artifact in a signing job. Check each file with
   `signtool verify /pa /all /tw /v` (warnings fail) and require
   `Get-AuthenticodeSignature` to report Valid, the configured signer subject,
   and a timestamp certificate. Then write a two-line signed hash manifest in
   standard SHA256SUMS format with file basenames only.

## Repack and finish

Run on Debian 13, with Python 3.11+ and its `nsis` package. Use the source
checkout at the verified tag commit plus a trusted copy of these helpers
(the older tag may predate them). The repacker uses the existing
`packaging/windows/installer.nsi` and icon from the checkout with the same
`Target amd64-unicode` and plugins; upstream Windows NSIS releases generally
do not supply those AMD64 stubs/plugins. If the trusted helper resides outside
that checkout, copy it and its tests into the checkout's `packaging/windows/`
before running it.

```sh
python3 packaging/windows/repack-signed.py \
  --version <version> \
  --source-zip NoteBrace-<version>-windows-x64.zip \
  --source-sha256 <verified-original-zip-sha256> \
  --signed-dir <directory-containing-only-the-two-verified-exes> \
  --signed-sums <two-line-signed-sha256sums> \
  --out <new-staging-directory>
```

The repacker preserves the exact licence bytes, verifies the two signed
hashes, and rejects executable differences unrelated to normal Authenticode
signing metadata. It is **not** a certificate/chain or timestamp verifier.
It writes a portable ZIP and an intentionally named `-setup-unsigned.exe`
for the last signing stage. No old output is replaced.

In a second protected Windows signing job, rename setup to its final name
and sign only setup with the same action and validation. The resulting
outer signature does not sign NSIS's generated `uninstall.exe`; do not claim
that it does. In an isolated verification job without signing credentials,
verify setup and both inner EXEs again, compare their hashes in the final
portable ZIP and fresh installation against the signed manifest, and run
the packaged relaunch smoke. Record SHA-256 sums **after** all signing; only
the final verified setup, ZIP, and sums should enter any later manual release
draft. Do not upload the staging setup or its checksum as release files.

Run the local synthetic repack suite with
`python3 packaging/windows/test-repack-signed.py` on Debian with NSIS installed.
It uses inert synthetic PE files and exercises the real installer compiler;
it does not generate or validate a real Authenticode signature.
