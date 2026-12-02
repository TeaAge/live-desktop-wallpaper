# Signieren der exe

Ohne Signatur zeigt Windows beim ersten Start „Der Computer wurde durch Windows geschützt“.
Mit einer Code-Signatur verschwindet die Warnung, sobald das Zertifikat genug Ansehen hat.

## Kostenlos für Open Source: SignPath Foundation

1. Auf <https://signpath.org> das Projekt anmelden (GitHub-Repository, Lizenz, Beschreibung).
   Das muss der Inhaber des Repositorys selbst tun.
2. Nach der Freigabe im SignPath-Projekt ein „Artifact configuration“ für eine einzelne
   PE-Datei anlegen und eine Signing Policy (z. B. `release-signing`).
3. Im GitHub-Repository unter Settings → Secrets and variables → Actions eintragen:
   - Secrets: `SIGNPATH_API_TOKEN`, `SIGNPATH_ORGANIZATION_ID`
   - Variablen: `SIGNPATH_PROJECT`, `SIGNPATH_POLICY`
4. Ab dann signiert `.github/workflows/release.yml` jede getaggte Version automatisch, bevor die
   Prüfsumme berechnet und der Release-Entwurf angelegt wird.

## Alternative: Azure Trusted Signing

Etwa 10 US-Dollar im Monat, Identitätsprüfung durch Microsoft. Eingebunden würde es an
derselben Stelle im Workflow (Schritt „Sign“) mit `azure/trusted-signing-action`.
