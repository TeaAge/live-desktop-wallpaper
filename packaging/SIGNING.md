# Signing the exe

Without a signature, Windows shows "Windows protected your PC" on the first start. With a code
signature the warning disappears once the certificate has built up enough reputation.

## Free for open source: SignPath Foundation

1. Register the project at <https://signpath.org> (GitHub repository, licence, description).
   The owner of the repository has to do this themselves.
2. After approval, create an "Artifact configuration" for a single PE file in the SignPath
   project, and a signing policy (e.g. `release-signing`).
3. In the GitHub repository under Settings → Secrets and variables → Actions, add:
   - Secrets: `SIGNPATH_API_TOKEN`, `SIGNPATH_ORGANIZATION_ID`
   - Variables: `SIGNPATH_PROJECT`, `SIGNPATH_POLICY`
4. From then on `.github/workflows/release.yml` signs every tagged version automatically,
   before the checksum is calculated and the draft release is created.

## Alternative: Azure Trusted Signing

About 10 US dollars a month, identity check by Microsoft. It would be integrated at the same
place in the workflow (step "Sign") with `azure/trusted-signing-action`.
