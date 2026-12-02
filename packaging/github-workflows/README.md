# GitHub Actions

`ci.yml` (bauen und testen bei jedem Push) und `release.yml` (Release-Entwurf bei einem
Versions-Tag) gehören nach `.github/workflows/`. Sie liegen hier, weil das Hochladen von
Workflow-Dateien das Recht `workflow` für das GitHub-Token braucht:

```powershell
gh auth refresh -h github.com -s workflow
```

Danach die beiden Dateien nach `.github/workflows/` verschieben und pushen.
