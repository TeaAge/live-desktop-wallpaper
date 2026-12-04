# Signing the executable

Without a signature, Windows displays “Windows protected your PC” the first time the program is launched. A code-signing certificate removes the warning once it has built up enough reputation.

## Free for open source: SignPath Foundation

1. Register the project at <https://signpath.org> (GitHub repository, license, description). The repository owner must do this.
2. After approval, create an “Artifact configuration” for a single PE file in the SignPath project and a signing policy (e.g. `release-signing`).
3. In the GitHub repository, go to Settings → Secrets and variables → Actions and add:
   - Secrets: `SIGNPATH_API_TOKEN`, `SIGNPATH_ORGANIZATION_ID`
   - Variables: `SIGNPATH_PROJECT`, `SIGNPATH_POLICY`
4. From then on, `.github/workflows/release.yml` automatically signs every tagged version before calculating the checksum and creating the draft release.

## Alternative: Azure Trusted Signing

About US$10 per month, with identity verification by Microsoft. It would be integrated at the same point in the workflow (the “Sign” step) using `azure/trusted-signing-action`.
