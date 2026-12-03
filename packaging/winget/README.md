# winget

The manifests under `manifests/` describe the windmill (Windmühle) as a "portable" package for
winget. After a release:

1. Set `InstallerSha256` in `TeaAge.Windmuehle.installer.yaml` to the checksum from the release's
   `Windmuehle.exe.sha256`.
2. Validate: `winget validate --manifest packaging\winget\manifests\t\TeaAge\Windmuehle\1.2.0`
   and test locally with `winget install --manifest ...` (this needs
   `winget settings --enable LocalManifestFiles` to be on).
3. Contribute the folder `manifests/t/TeaAge/Windmuehle/1.2.0` as a pull request to
   <https://github.com/microsoft/winget-pkgs> (or with `wingetcreate submit`).

After that anyone can install it with `winget install TeaAge.Windmuehle`.
