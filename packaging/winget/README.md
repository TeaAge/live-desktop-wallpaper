# winget

The manifests under `manifests/` describe Windmühle as a “portable” package for winget.
After a release:

1. Set `InstallerSha256` in `TeaAge.Windmuehle.installer.yaml` to the checksum in the release's
   `Windmuehle.exe.sha256` file.
2. Validate it with `winget validate --manifest packaging\winget\manifests\t\TeaAge\Windmuehle\1.2.0`
   and test locally with `winget install --manifest ...` (enable it first with
   `winget settings --enable LocalManifestFiles`).
3. Submit the `manifests/t/TeaAge/Windmuehle/1.2.0` directory to
   <https://github.com/microsoft/winget-pkgs> in a pull request (or use `wingetcreate submit`).

After that, anyone can install it with `winget install TeaAge.Windmuehle`.
