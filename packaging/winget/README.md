# winget

Die Manifeste unter `manifests/` beschreiben die Windmühle als „portable“ Paket für winget.
Nach einem Release:

1. `InstallerSha256` in `TeaAge.Windmuehle.installer.yaml` auf die Prüfsumme aus
   `Windmuehle.exe.sha256` des Releases setzen.
2. Prüfen: `winget validate --manifest packaging\winget\manifests\t\TeaAge\Windmuehle\1.2.0`
   und lokal testen mit `winget install --manifest ...` (dafür muss
   `winget settings --enable LocalManifestFiles` an sein).
3. Den Ordner `manifests/t/TeaAge/Windmuehle/1.2.0` per Pull Request zu
   <https://github.com/microsoft/winget-pkgs> beitragen (oder mit `wingetcreate submit`).

Danach installiert jeder mit `winget install TeaAge.Windmuehle`.
