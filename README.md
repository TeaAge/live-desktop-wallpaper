# Windmühle – Wallpaper-Engine für Windows

Eine kleine, sehr sparsame Wallpaper-Engine für Windows, geschrieben in Rust. Sie zeichnet
hinter die Desktop-Symbole, auf jedem Monitor:

- **Simulationen**: die Windmühle aus der IMO 2011 (Aufgabe 2), Spiel des Lebens,
  Vogelschwarm, Reaktion und Diffusion, Doppelpendel, Lorenz-Attraktor, Fourier-Epizykel,
  Sonnensystem in Echtzeit, Mandelbrot-Zoom, Himmel nach Tageszeit, Polarlicht, Plasma, ein
  Klangspektrum, das auf den Ton des PCs reagiert, und das Katzenhaus mit Pixel-Katzen
  (siehe [docs/KATZE.md](docs/KATZE.md)).
- **Shader**: eigene HLSL-Dateien und Shadertoy-GLSL (`mainImage`, `iTime`, `iMouse`, Ton
  als `iChannel0`).
- **Videos**: eigener Decoder für H.264 und HEVC direkt auf der Grafikkarte (ohne
  Windows-Erweiterung), alles andere über Media Foundation, auf Wunsch mit Ton.
- **Bilder und GIFs**.

Dazu, unabhängig vom Hintergrund: **eine Katze, die auf dem Desktop lebt**. Sie läuft über
Taskleiste und Fensterkanten, schläft auf stillen Fenstern, spielt mit Feder, Laserpunkt und
Ball, lässt sich streicheln und merkt sich, wie man mit ihr umgeht; auf Wunsch mit KI
(lokal über Ollama, Gespräche über Claude). Siehe [docs/KATZE.md](docs/KATZE.md).

Gefunden werden die Wallpapers aus **Wallpaper Alive**, die Video-Wallpapers aus **Wallpaper
Engine**, die Bibliothek von **Lively Wallpaper** und eigene Ordner. Fremdbibliothek ist nur
der Video-Parser aus [cros-codecs](https://github.com/chromeos/cros-codecs) (BSD-3-Clause).

Dieser Branch enthält nur die Wallpaper-Engine (`core/` und `wallpaper/`). Die
Browser-Debug-Ansicht, die C-Schnittstelle und die alte Maschinencode-Version liegen auf
`main`.

**Herunterladen:** `Windmuehle.exe` aus den
[Releases](https://github.com/TeaAge/windmill/releases/latest) laden, doppelklicken,
„Starten“.

```
core/       windmill-core       reines Rust: Windmühlen-Simulation, Stile, Klänge (kein unsafe)
cat/        windmill-cat        reines Rust: die Katze (Körper, Animation, Verhalten, Stimmung,
                                Spielzeug, Stimme, Software-Renderer; kein unsafe)
wallpaper/  windmill-wallpaper  das Programm
            app.rs        Monitore, Bildtakt, Pausenregeln, Ton-Bedingungen, Playlist, Tray-Menü
            gpu.rs        ein D3D11-Gerät für alles: Dreiecke, Shader, Swapchains
            scene.rs      Szenen-Schnittstelle, Bibliothekswert → Szene
            scenes/       windmill, sims (Leben, Schwarm, Pendel, …), reaction, shader (HLSL),
                          glsl (Shadertoy, OpenGL), picture, video
            dxva.rs       eigener H.264- und HEVC-Decoder auf der GPU (D3D11/DXVA)
            video.rs      Videos: eigener Decoder oder Media Foundation
            mp4.rs        MP4-Leser (avcC/hvcC, Sample-Tabellen)
            sound.rs      Mischer (WASAPI), Videoton, „anderes Programm spielt Ton“, Loopback-Spektrum
            desktop.rs    Hintergrund-Ebene (auch Windows 11 24H2), Monitore, Verdeckt-Erkennung
            library.rs    Hintergründe finden (Wallpaper Alive, Wallpaper Engine, Lively, Ordner)
            launcher.rs   Einstellungsfenster mit Vorschaubildern, thumbs.rs macht sie
            update.rs     Update-Prüfung (abschaltbar, SHA-256-geprüft)
            install.rs    Einrichten, Autostart, Deinstallieren
            katze/        die Katze als eigener Prozess (--katze): Fenster, Desktop-Karte,
                          Tray-Menü, Ton, katze.ini, optionale KI (ki.rs, chat.rs)
packaging/  winget-Manifeste, Anleitung zum Signieren
docs/       Bilder, KATZE.md (die Desktop-Katze), ZUKUNFT-KATZE.md (ihr ursprünglicher Plan)
```

## Die Windmühle

| | | |
|---|---|---|
| ![Klassik](docs/stile/1-klassik.jpg) **1 Klassik** | ![Aurora](docs/stile/2-aurora.jpg) **2 Aurora** | ![Tinte](docs/stile/3-tinte.jpg) **3 Tinte** |
| ![Neon](docs/stile/4-neon.jpg) **4 Neon** | ![Minimal](docs/stile/5-minimal.jpg) **5 Minimal** | ![Fadenkunst](docs/stile/6-fadenkunst.jpg) **6 Fadenkunst** *(exp.)* |
| ![Kosmos](docs/stile/7-kosmos.jpg) **7 Kosmos** *(exp.)* | ![Kaleidoskop](docs/stile/8-kaleidoskop.jpg) **8 Kaleidoskop** *(exp.)* | ![Oszilloskop](docs/stile/9-oszilloskop.jpg) **9 Oszilloskop** *(exp.)* |

### Stile

Jeder Stil ist im Kern ein Datensatz (`core/src/style.rs`). Die Oberfläche setzt jede
Effekt-Art einmal um, der Stil wählt nur die Parameter. So sieht er auf jeder Plattform gleich
aus.

- **Klassik**: goldene Linie mit weichem Fächer auf Nachtblau.
- **Aurora**: Polarlicht. Die Farbe folgt der Richtung der Linie, der Fächer leuchtet lange nach.
- **Tinte**: Tusche auf Papier, Tintenringe bei jedem Treffer, roter Siegelpunkt.
- **Neon**: Synthwave mit Gitterboden bis zum Horizont.
- **Minimal**: Schwarz und Weiß ohne Effekte.
- **Fadenkunst** *(experimentell)*: Bei jedem Treffer bleibt die ganze Linie als Faden stehen.
  Daraus wachsen Hüllkurven.
- **Kosmos** *(experimentell)*: Sternenhimmel. Aufeinanderfolgende Drehpunkte werden zu
  Sternbildern verbunden.
- **Kaleidoskop** *(experimentell)*: sechsfach gedreht und gespiegelt, in allen
  Regenbogenfarben.
- **Oszilloskop** *(experimentell)*: grüner Phosphor mit Raster und Scanlines.

Beim Wechsel blenden die Stile weich ineinander über.

Startlinien:
- **Balanced (Beweis)**: die Konstruktion aus dem Beweis. Jeder Punkt wird in jeder halben
  Umdrehung Drehpunkt.
- **Random**: zufälliger Drehpunkt und zufällige Richtung.
- **Hull edge**: eine Stützgerade der konvexen Hülle. Nur die Ecken der Hülle werden je
  besucht. Das zeigt, warum die Wahl der Startlinie wichtig ist.

## Das Hintergrundbild

### Einrichten

1. [`Windmuehle.exe`](https://github.com/TeaAge/windmill/releases/latest) herunterladen.
2. Doppelklicken. Windows zeigt bei neuen, unsignierten Programmen vielleicht „Der Computer
   wurde durch Windows geschützt“: auf „Weitere Informationen“ und dann „Trotzdem ausführen“
   klicken.
3. Links einen Hintergrund wählen und auf **Starten** klicken. Fertig.

Voraussetzung: Windows 10 oder 11 (64 Bit) mit Direct3D 11. Getestet ist es auf Windows 10 mit
einer NVIDIA-Karte und zwei Monitoren. Windows 11 (auch 24H2) und andere Grafikkarten sind
noch ungetestet.

„Starten“ kopiert das Programm nach `%LOCALAPPDATA%\Programs\Windmuehle`, legt einen Eintrag im
Startmenü an, startet die Windmühle mit Windows (abschaltbar) und startet sie sofort. Eine
Datei, die man auf die exe zieht, wird sofort zum Hintergrund.

![Einstellungsfenster](docs/launcher.png)

Das Einstellungsfenster zeigt links jeden Hintergrund als Vorschaubild. Simulationen werden
dafür kurz echt gerendert, Videos zeigen das Vorschaubild ihrer Quelle oder Windows'
Miniaturbild. Oben wählt man, was laufen soll:

- **Ein Hintergrund**: Ein Klick auf ein Bild nimmt es. Darüber die Monitore: alle gleich,
  nur Monitor 1, 2, … (jeder bekommt sein eigenes Bild) oder ein Bild über alle gespannt.
- **Playlist**: Ein Klick nimmt ein Bild dazu oder wieder heraus, daneben stehen Intervall
  und Zufall.

Dateien und Ordner kann man ins Fenster ziehen. Rechts liegen vier Reiter:

- **Darstellung**: Anpassung von Videos und Bildern, Bildrate aller Animationen (Videos
  behalten ihre eigene); ist die Windmühle gewählt, ihre Stil, Punkte, Tempo, Richtung,
  Startlinie, Spur, Leuchtkraft, automatische Wechsel, Fortschritt.
- **Ton**: an/aus, Lautstärke, Klang der Windmühle und wann Ton erlaubt ist (siehe unten).
- **Wechsel**: Überblenden, Zeitplan (z. B. ab 7 Uhr die Windmühle, ab 20 Uhr ein
  Nachtvideo), eigene Ordner.
- **System**: Akkubetrieb, Ruhen bei verdecktem Desktop, Fernzugriff und bestimmten
  Programmen, Standbilder an Windows übergeben, Maus, Tastenkürzel, Sprache (Deutsch/
  Englisch), Update-Prüfung, Autostart.

Läuft der Hintergrund, wirkt jede Änderung sofort, ohne Neustart. Das Menü am Symbol in
der Taskleiste hat die wichtigsten Einstellungen, dazu Pause, nächster Hintergrund, Ton und
Beenden.

**Tastenkürzel** (abschaltbar): Strg+Alt+P Pause, Strg+Alt+N nächster Hintergrund,
Strg+Alt+M Ton an/aus. Ist ein Kürzel schon vergeben, steht das im Protokoll.

**Entfernen:** In den Windows-Einstellungen unter „Apps & Features“ → „Windmühle“ →
Deinstallieren, oder im Einstellungsfenster „Deinstallieren …“.

### Was es zeigen kann

| Art | Weg |
|---|---|
| Windmühle und andere Simulationen | Rust, gezeichnet als Dreiecke mit einem Upload pro Bild |
| Reaktion und Diffusion | Gray-Scott auf der GPU (zwei Float-Texturen im Wechsel) |
| Mandelbrot, Himmel, Polarlicht, Plasma, eigene `.hlsl` | Pixel-Shader auf D3D11; weiche Shader in halber Auflösung |
| Shadertoy-GLSL (`.glsl`, `.frag`) | OpenGL 3.3, nur solange so ein Shader läuft |
| Video H.264 und HEVC (MP4) | eigener Decoder: Hardware-Decoder der GPU direkt über D3D11/DXVA, Bild bleibt auf der GPU |
| Video WebM/VP9, AV1, MKV, … | Media Foundation (VP9/AV1 brauchen die kostenlosen Windows-Erweiterungen) |
| GIF | jedes Einzelbild einmal als Textur, ein Zeitgeber weckt nur zum nächsten Bild |
| Bild | einmal gezeichnet, danach läuft nichts; auf Wunsch übernimmt Windows selbst |

Eigene Shader liegen in `%APPDATA%\Windmill\shader` (beim ersten Start mit zwei Beispielen)
oder irgendwo, über „Andere Datei …“. HLSL-Shader schreiben
`float4 mainImage(float2 fragCoord)` und haben `iTime`, `iResolution`, `iMouse`, `iDate`,
`iFrame`, `iAudio[8]` (32 Frequenzbänder) und `iChannel0`. GLSL-Shader sind Shadertoy-Code,
wie er ist.

**Mehrere Monitore**: Jeder Monitor hat sein eigenes Fenster. Zeigen zwei Monitore dasselbe
Video oder GIF, teilen sie sich Decoder und Texturen. Nur die Skalierung läuft pro Monitor.
Verdeckt ein Vollbildspiel einen Monitor, ruht nur dieser.

**Wechsel**: Playlist, Zeitplan und Ordner-Diashows blenden weich über (einstellbar).

### Ton

Aus als Standard. Eingeschaltet spielen Videos mit Tonspur ihren Ton, und die Windmühle
spielt bei jedem Treffer eine Note (Zupfen, Glocke, Marimba oder Klick, pentatonisch). Ton ist
nur zu hören, wenn alle gewählten Bedingungen passen:

- kein Fenster offen (freier Desktop),
- der Desktop ist im Vordergrund,
- kein anderes Programm spielt gerade Ton (über die Audio-Sitzungen von Windows).

Bei Vollbild, Sperre, Pause und verdecktem Desktop ist es ohnehin still. Der Ton blendet in
einer Viertelsekunde ein und aus. Beim eigenen Decoder ist der Ton die Uhr, und das Bild folgt
ihm. Ohne etwas zu spielen, ist das Audiogerät geschlossen.

### Sparsam

Gemessen auf einer GTX 1080 Ti (i7-7700) mit 200-Hz-Monitor, CPU-Anteil eines Kerns. 1.1 und
1.2 liefen jeweils direkt nacheinander unter denselben Bedingungen. Die Videos wurden in einem
starken Energiesparmodus gemessen (die absoluten Werte sind dort höher als bei vollem Takt, die
Verhältnisse gelten trotzdem); Windmühle und Simulationen bei vollem Takt. Auf 200 Hz zeichnet
„60 Bilder/s“ jedes dritte Bild, also 67 Bilder/s.

| Hintergrund | 1.1 | 1.2 |
|---|---|---|
| Windmühle, Fenster 1920×1080, 60 Bilder/s | 6,0 %, 159 MB RAM | **5,3 %, 63 MB RAM** |
| Windmühle als Hintergrund auf zwei Monitoren (2560×1440 + 1920×1080) | – (nur ein Monitor) | 8–11 % |
| Video 4K60 H.264, Fenster 1920×1080 | 33 % (Media Foundation) | **11 %** (eigener Decoder) |
| Video 4K30 H.264, Fenster 1920×1080 | 16 % | **11 %** |
| Video 4K30 HEVC, Fenster 1920×1080 | 17 % | **9 %** |
| Bild als Hintergrund (auch an Windows übergeben) | – | **0,0 %** |
| Spiel des Lebens (15/s) / Schwarm (67/s) / Himmel (20/s) / Mandelbrot (33/s), zwei Monitore | – | 10 % / 5 % / 4 % / 3 % |
| Verdeckt, gesperrt, Bildschirm aus | 0 % | 0 % |
| Einstellungsfenster, offen ohne Eingabe | 0 % | 0 % |

Was dafür sorgt:
- **Ein Grafikgerät**: Alles zeichnet mit D3D11. OpenGL wird nur für GLSL-Shader geladen.
- **Ein Upload pro Bild**: Alle Dreiecke eines Bildes gehen in einem Stück auf die GPU.
- **Wartbare Swapchain**: Das Programm rendert erst, wenn das letzte Bild gezeigt ist, und
  wartet dabei im Kernel, nicht in einer Schleife.
- **Takt**: Simulationen warten auf jeden n-ten Bildaufbau
  (`D3DKMTWaitForVerticalBlankEvent`). Videos mit eigenem Decoder wachen genau dann auf, wenn
  das nächste Bild fällig ist, statt bei jedem Bildaufbau eines 200-Hz-Monitors.
- **Ruhen**:
  - wenn ein Fenster den Monitor verdeckt, auch wenn mehrere Fenster ihn zusammen ganz
    verdecken,
  - bei Sperrbildschirm und ausgeschaltetem Bildschirm,
  - bei Remotedesktop (abschaltbar),
  - wenn ein gewähltes Programm läuft (z. B. `game.exe`),
  - im Akkubetrieb mit halber Bildrate oder ganz pausiert.
- **Standbilder an Windows**: Auf Wunsch zeigt Windows selbst das Bild. Beim Wechsel oder
  Beenden kommt das vorige Windows-Hintergrundbild zurück.

### Robust

- **Windows 11 24H2**: Dort liegen Symbole und Hintergrund-Ebene beide in `Progman`. Die
  Engine erkennt das und setzt ihr Fenster dazwischen. Das ist ungetestet, weil hier kein
  Windows 11 läuft.
- **Treiber-Reset**: Geht das D3D11-Gerät verloren (Treiber-Update, Standby), baut die Engine
  Gerät und Swapchains neu auf. Die Windmühle behält ihren Stand.
- **Explorer-Neustart, Monitore ändern sich**: Die Fenster werden neu angebunden.

### Updates

Im Reiter System lässt sich einschalten, dass die Engine einmal am Tag auf GitHub nach einer
neuen Version sieht. Dabei wird nur `api.github.com` mit einem allgemeinen User-Agent gefragt.
Gibt es eine, zeigt das Tray-Symbol einen Hinweis. „Update installieren“ lädt die exe,
vergleicht ihre SHA-256 mit den Release-Notizen und ersetzt die installierte Version. Die
Einstellungen bleiben.

### Selbst bauen

```powershell
powershell -ExecutionPolicy Bypass -File build_wallpaper.ps1 -Start
```

Das baut `dist\windmill-wallpaper.exe` (und dieselbe Datei als `dist\Windmuehle.exe` für
Releases) und startet sie als Hintergrundbild. Ohne Visual-C++-Build-Tools installiert das
Skript beim ersten Mal die GNU-Variante von Rust, die ihren eigenen Linker mitbringt (ohne
Admin-Rechte). Die Einstellungen liegen in `%APPDATA%\Windmill\wallpaper.ini`, ein Protokoll
in `wallpaper.log`.

GitHub Actions baut und testet jeden Push (`.github/workflows/ci.yml`). Ein Tag `v*` baut die
Release-exe, signiert sie auf Wunsch über SignPath (`packaging/SIGNING.md`) und legt einen
Release-Entwurf mit Prüfsumme an. Für winget liegen Manifeste in `packaging/winget`.

| Option | Wirkung |
|---|---|
| *(keine)* | Einstellungsfenster öffnen |
| `DATEI` | diese Datei (oder diesen Ordner) als Hintergrund setzen und zeigen |
| `--hintergrund` | als Hintergrundbild starten (so startet sie der Autostart) |
| `--deinstallieren` | Windmühle entfernen (nach Rückfrage) |
| `--szene X` | X zeigen: `windmuehle`, `leben`, `schwarm`, `reaktion`, `pendel`, `lorenz`, `fourier`, `sonnensystem`, `mandelbrot`, `himmel`, `polarlicht`, `plasma`, `spektrum` oder eine Datei |
| `--fenster` | in einem normalen Fenster statt als Hintergrund (Tasten `1`–`9`, `←` `→`, Leertaste, `N`, `R`, `Esc`, Rechtsklick = Menü) |
| `--beenden` | laufendes Hintergrundbild beenden |
| `--stil N` | mit Stil N starten |
| `--screenshot DATEI --frames N --vorlauf S` | S Sekunden vorsimulieren, nach N Bildern als BMP speichern und beenden |
| `--stunden H` | die Windmühle so starten, als liefe sie schon H Stunden |
| `--diagnose` | Monitore, Hintergrund-Ebene, Grafik und verdeckende Fenster ins Protokoll schreiben |

Für Messungen und Tests: `WINDMILL_STATS=1` schreibt alle 10 s Bildrate und Zeiten ins
Protokoll, `WINDMILL_INI=datei` nimmt eine andere Einstellungsdatei,
`WINDMILL_IMMER_ZEICHNEN=1` zeichnet auch hinter Fenstern, `WINDMILL_MEDIA_ENGINE=1` spielt
Videos über Media Foundation statt über den eigenen Decoder.

### Fortschritt der Windmühle

Die Punkte zeigen, wie lange die Windmühle schon läuft. Alles hängt nur an den Treffern der
Linie (`wallpaper/src/progress.rs`):

Es funktioniert wie ein Kilometerzähler mit drei Rädern:

1. **Wachsen**: Am Anfang sind alle Punkte blass und klein (30 % der normalen Größe). Jeder
   Treffer macht den getroffenen Punkt ein kleines Stück größer, bis er 125 % der normalen
   Größe hat. Ein Schritt ist so bemessen, dass die am seltensten getroffenen Punkte (etwa
   ein Treffer pro halber Umdrehung) nach rund 40 Minuten voll sind, bei jedem Tempo.
2. **Lila-Runden**: Danach wird jeder getroffene Punkt mit jedem Treffer ein Stück
   dunkellila. Nach 20 Treffern ist er ganz dunkellila. Sind **alle** ganz dunkellila,
   bekommt ein zufälliger Punkt einen **Grün-Segen**, und alle Punkte werden wieder blass.
3. **Grüner Kern**: Grün ist keine Tönung. Ein gesegneter Punkt hat einen grünen Kern in der
   Mitte, der mit jedem Grün-Segen größer wird (20 Segen = größter Kern, 75 % des Radius).
   Drumherum sieht die Kugel aus wie alle anderen und wird in jeder Runde wieder lila. Der
   Kern bleibt.
4. **Rot**: Haben **alle** Punkte den größten Kern, verschwinden die Kerne, alles wird
   blass, und ein zufälliger Punkt bekommt einen **Rot-Segen**. Rot bleibt für immer: Das Lila
   dieses Punkts ist ab dann röter. Nach 3 Rot-Segen ist es ganz rot. Sind alle ganz rot,
   ist der Fortschritt fertig.

Der Zufall ist eine feste Zahlenfolge und wählt immer unter den Punkten, die noch einen Segen
annehmen können. Dadurch hängt alles nur von den Treffern ab.

**Punkt S** ist ein normaler Punkt der Windmühle, immer so groß und so gefärbt wie die anderen.
Er wird aber als ganz dünner Umriss gezeichnet, dessen Inneres sich im Uhrzeigersinn ab 12 Uhr
füllt. Der gefüllte Anteil ist der durchschnittliche Größenfortschritt aller Punkte: Bei 25 %
ist ein Viertelkreis gefüllt.

Bei 10 °/s und 24 Punkten (gemessen): voll gewachsen nach etwa 40 min. Eine Lila-Runde dauert
etwa 6 min. Alle 480 Grün-Segen sind nach etwa 49 h verteilt, dann kommt der erste Rot-Segen.
Bis alle 72 Rot-Segen verteilt sind, vergehen rund 150 Tage Laufzeit.

![Fortschritt nach 45 min, 4 h, 30 h und 52 h](docs/fortschritt-lang.png)
![Grüne Kerne nach 30 h (vergrößert)](docs/gruener-kern.png)
![Punkt S nach 6, 12, 20 und 30 Minuten (vergrößert)](docs/punkt-s.png)

**Kein Unterschied durch Pausen beim Zeichnen**: Die Simulation folgt der echten Uhr. Solange
nichts gezeichnet wird (Vollbild, maximiertes Fenster, Sperrbildschirm), rechnet sie im
Hintergrund weiter, Treffer für Treffer. Kommt der Desktop wieder, steht alles genau dort, wo
es ohne Unterbrechung stünde. Ein Test vergleicht 3 Stunden mit 66,7 Bildern pro Sekunde mit 3
Stunden mit 10-Minuten-Lücken: Treffer, Segen und Zufall sind identisch. 52 Stunden nachzurechnen
dauert etwa eine Sekunde. Nur „Pause“ im Menü hält die Zeit
wirklich an.

Im Menü unter „Fortschritt“: Anzeigen an/aus, zählt ab Start der Windmühle oder ab
Windows-Start (dann wird beim Start die ganze Betriebszeit nachgerechnet), von vorn beginnen.
`--stunden H` startet so, als liefe sie schon H Stunden.
Hinweis: Mit dem Windows-Schnellstart zählt „ab Windows-Start“ ab dem letzten echten
Neustart, nicht ab dem letzten Herunterfahren.

## Tests

Die Unit-Tests des Kerns prüfen die Invarianten aus dem Beweis:
- Die Anzahl der Punkte auf jeder Seite bleibt konstant.
- Im Modus „Balanced“ wird jeder Punkt besucht.
- Im Modus „Hull edge“ bleibt eine Seite leer.
- Eine Größenänderung erhält die Seiten.
- Sehr hohe Geschwindigkeiten führen zu keinem Hänger.
- Sehnen und Ringe entstehen bei jedem Treffer und verschwinden nach ihrer Lebensdauer.
- Alle Stile erzeugen gültiges JSON und haben eindeutige Namen.

Die Tests der Katze (`cat/`) laufen auch unter Linux und prüfen unter anderem: Plattformen
aus Fenstern und Taskleiste, verdeckte Kanten, Wege über Fenster und Monitore, dass sie fällt,
wenn ein Fenster schließt, und mitfährt, wenn es sich bewegt, dass Pfoten nicht rutschen,
Stufen der Kränkung und Versöhnen, das Leckerli-Limit, ein ganzer simulierter Tag sowie
Spielen, Streicheln und Ball. Unter Windows kommen Einstellungsdatei, JSON und die
Adressprüfung der lokalen KI dazu.

```powershell
cargo +stable-x86_64-pc-windows-gnu test --workspace --release
```

