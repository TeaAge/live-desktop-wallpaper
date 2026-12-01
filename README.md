# Windmühle

Animation des Windmühlen-Prozesses aus der IMO 2011, Aufgabe 2. Wenn die Linie einen Punkt
trifft, ertönt ein Klang. Die gesamte Logik steckt in einem plattformunabhängigen Rust-Kern.
Die Browser-Seite dient nur zum Debuggen. Derselbe Kern soll später auch andere Oberflächen
antreiben, etwa ein Desktop-Programm oder ein Hintergrundbild.

| | | |
|---|---|---|
| ![Klassik](docs/stile/1-klassik.jpg) **1 Klassik** | ![Aurora](docs/stile/2-aurora.jpg) **2 Aurora** | ![Tinte](docs/stile/3-tinte.jpg) **3 Tinte** |
| ![Neon](docs/stile/4-neon.jpg) **4 Neon** | ![Minimal](docs/stile/5-minimal.jpg) **5 Minimal** | ![Fadenkunst](docs/stile/6-fadenkunst.jpg) **6 Fadenkunst** *(exp.)* |
| ![Kosmos](docs/stile/7-kosmos.jpg) **7 Kosmos** *(exp.)* | ![Kaleidoskop](docs/stile/8-kaleidoskop.jpg) **8 Kaleidoskop** *(exp.)* | ![Oszilloskop](docs/stile/9-oszilloskop.jpg) **9 Oszilloskop** *(exp.)* |

**Als Hintergrundbild für Windows:** `Windmuehle.exe` aus den
[Releases](https://github.com/TeaAge/windmill/releases/latest) laden, doppelklicken,
„Starten“. Mehr dazu unter [Hintergrundbild für Windows](#hintergrundbild-für-windows).

> Die frühere Version in handgeschriebenem x86-64-Maschinencode liegt jetzt in
> [`maschinencode/`](maschinencode/). Der alte Stand des Repos ist außerdem mit dem Tag
> `maschinencode-v1` markiert.

```
core/   windmill-core  reines Rust: keine Abhängigkeiten, kein unsafe, kein I/O
        sim.rs    exakte, ereignisgesteuerte Simulation, Startmodi, Spur, Treffer-Ereignisse
        audio.rs  Pentatonik-Notenzuordnung und additiver Synthesizer (Pluck/Glocke/Marimba/Klick)
        style.rs  die 9 Stile als Daten (Farben, Größen, Effekte)
ffi/    windmill-ffi   C-ABI (cdylib) für die wasm-Ansicht und für native Hosts ohne Rust
        windmill.h     C-Header
web/    Debug-Ansicht (Canvas 2D + WebAudio), zeichnet nur, was der Kern liefert
wallpaper/  windmill-wallpaper  Live-Hintergrundbild für Windows (Win32 + OpenGL, ohne Ton)
tools/  run-wasi-tests.mjs  führt die Kern-Tests unter Node aus (ohne nativen Linker)
maschinencode/  die alte Version in reinem x86-64-Maschinencode (Linux-Terminal)
```

## Debug-Ansicht starten

`web/index.html` per Doppelklick öffnen. Das wasm ist base64-kodiert in `web/windmill_wasm.js`
eingebettet. Deshalb funktioniert `file://`, und es wird kein Server gebraucht.

Nach Änderungen am Rust-Code neu bauen:

```powershell
powershell -ExecutionPolicy Bypass -File build_web.ps1
```

Tasten: `1`–`9` oder `←` `→` Stil · `Leertaste` Pause · `N` zum nächsten Drehpunktwechsel ·
`R` neuer Seed · `H` Einstellungen ein/aus · `M` Ton aus · `Shift`+Klick fügt einen Punkt hinzu.

Im Einstellungsmenü:

| Regler | Bereich | Schritt |
|---|---|---|
| Punkte | 2–80 | 1 |
| Tempo | 1–90 °/s | 0,5 |
| Lautstärke | 0–100 % | 1 |
| Max. Töne | 1–20 pro s | 1 |
| Spur | 0–3 s | 0,05 |
| Leuchtkraft | 0–150 % | 5 % |

Dazu kommen Stil, Drehrichtung, Startlinie, Seed, Instrument und Debug-Overlays: Punkte nach
Seite einfärben, Drehpunkt-Zähler und Statistik (mit Zeichenzeit pro Frame).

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

### Leistung

`windmillBench()` in der Browser-Konsole misst die Zeichenzeit pro Frame für jeden Stil,
einschließlich der GPU-Arbeit. Gemessen bei 1024×768:

| | Klassik | Aurora | Tinte | Neon | Minimal | Fadenkunst | Kosmos | Kaleidoskop | Oszilloskop |
|---|---|---|---|---|---|---|---|---|---|
| Standard (24 Punkte, 30 °/s) | 0,32 ms | 0,62 ms | 0,43 ms | 0,47 ms | 0,38 ms | 0,32 ms | 0,62 ms | 5,2 ms | 0,42 ms |
| Maximum (80 Punkte, 60 °/s) | 0,62 ms | 1,07 ms | 1,07 ms | 0,69 ms | 0,48 ms | 0,39 ms | 0,93 ms | 12,8 ms | 0,68 ms |

Damit das so schnell bleibt:
- Die Geometrie wird pro Frame nach Farbe und Helligkeit in wenige Pfade gebündelt.
- Hintergrund, Raster, Vignette, Scanlines und das Leuchten sind vorgerendert.
- Kaleidoskop zeichnet alles zwölfmal und rendert deshalb mit 1× Pixeldichte.

Startlinien:
- **Balanced (Beweis)**: die Konstruktion aus dem Beweis. Jeder Punkt wird in jeder halben
  Umdrehung Drehpunkt, und die L/R-Zählung in der Statistik ändert sich nie.
- **Random**: zufälliger Drehpunkt und zufällige Richtung.
- **Hull edge**: eine Stützgerade der konvexen Hülle. Nur die Ecken der Hülle werden je
  besucht. Das zeigt, warum die Wahl der Startlinie wichtig ist.

## Hintergrundbild für Windows

`wallpaper/` ist ein natives Windows-Programm, das die Windmühle als Live-Hintergrundbild auf
den Hauptbildschirm zeichnet: hinter die Desktop-Symbole, ohne Ton. Es benutzt den Rust-Kern
direkt (kein Browser, keine Fremdprogramme wie Wallpaper Engine). Eine einzige Datei, etwa
1 MB, ohne Installer und ohne Admin-Rechte.

### Einrichten

1. [`Windmuehle.exe`](https://github.com/TeaAge/windmill/releases/latest) herunterladen.
2. Doppelklicken. Windows zeigt bei neuen, unsignierten Programmen vielleicht „Der Computer
   wurde durch Windows geschützt“: auf „Weitere Informationen“ und dann „Trotzdem ausführen“
   klicken.
3. Im Fenster „Windmühle – Einstellungen“ auf **Starten** klicken. Fertig.

Voraussetzung: Windows 10 (64 Bit) und eine Grafikkarte mit OpenGL-Treiber. Getestet ist es
auf Windows 10 mit einer NVIDIA-Karte; Windows 11 ist noch ungetestet.

„Starten“ kopiert das Programm nach `%LOCALAPPDATA%\Programs\Windmuehle`, legt einen Eintrag im
Startmenü an, startet die Windmühle mit Windows (abschaltbar) und startet sie sofort. Die
heruntergeladene Datei kann danach gelöscht werden.

![Einstellungsfenster](docs/launcher.png)

Das Einstellungsfenster öffnet sich über das Startmenü („Windmühle“), über „Einstellungen …“
im Menü des Windmühlen-Symbols unten rechts in der Taskleiste oder durch einen Doppelklick auf
die exe. „Übernehmen“ ändert das laufende Hintergrundbild sofort, ohne Neustart; der
Fortschritt bleibt erhalten. Die Standardwerte: Stil Klassik, 24 Punkte, 10 °/s im
Uhrzeigersinn, ausgewogene Startlinie, Spur 1,5 s, Leuchtkraft 100 %, 60 Bilder/s, alle 15
Minuten neue Punkte, Fortschritt an, Ruhen bei Vollbild-Fenstern, mit Windows starten.

Das Menü am Symbol in der Taskleiste hat dieselben Einstellungen, dazu Pause, „Neue Punkte
jetzt“ und Beenden.

**Entfernen:** In den Windows-Einstellungen unter „Apps & Features“ → „Windmühle“ →
Deinstallieren, oder im Einstellungsfenster „Deinstallieren …“. Das beendet das
Hintergrundbild und löscht Programm, Autostart, Startmenü-Eintrag und Einstellungen.

### Selbst bauen

```powershell
powershell -ExecutionPolicy Bypass -File build_wallpaper.ps1 -Start
```

Das baut `dist\windmill-wallpaper.exe` (und dieselbe Datei als `dist\Windmuehle.exe` für
Releases) und startet sie als Hintergrundbild. Ohne Visual-C++-Build-Tools installiert das
Skript beim ersten Mal die GNU-Variante von Rust, die ihren eigenen Linker mitbringt (ohne
Admin-Rechte). Icon, Manifest und Versionsinfo schreibt `wallpaper/build.rs` direkt in die exe,
ein Resource-Compiler ist nicht nötig. Die Einstellungen liegen in
`%APPDATA%\Windmill\wallpaper.ini`, ein Protokoll in `wallpaper.log`.

| Option | Wirkung |
|---|---|
| *(keine)* | Einstellungsfenster öffnen |
| `--hintergrund` | als Hintergrundbild starten (so startet sie der Autostart) |
| `--deinstallieren` | Windmühle entfernen (nach Rückfrage) |
| `--fenster` | in einem normalen Fenster statt als Hintergrund (Tasten `1`–`9`, `←` `→`, Leertaste, `R`, `Esc`, Rechtsklick = Menü) |
| `--beenden` | laufendes Hintergrundbild beenden, das normale Hintergrundbild kommt zurück |
| `--stil N` | mit Stil N starten |
| `--screenshot DATEI --frames N --vorlauf S` | S Sekunden vorsimulieren, nach N Bildern als BMP speichern und beenden |
| `--diagnose` | ins Protokoll schreiben, welche Fenster den Desktop verdecken würden |

### Fortschritt (Branch `wallpaper-fortschritt`)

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

So funktioniert es:
- **Ebene hinter den Symbolen**: Die Nachricht `0x052C` an `Progman` teilt den Desktop in eine
  `WorkerW`-Ebene für das Hintergrundbild und eine für die Symbole. Das Fenster wird ein Kind
  der ersten. Nach einem Neustart des Explorers bindet es sich selbst wieder an.
- **Zeichnen**: `wallpaper/src/mesh.rs` macht aus Simulation und Stil Dreiecke (reines Rust,
  für andere Grafik-APIs wiederverwendbar), `render.rs` zeichnet sie mit OpenGL 1.1 und 4x
  MSAA. Alle 9 Stile sehen aus wie in der Debug-Ansicht.
- **Sparsam**: Der Takt wartet in einem Hilfsthread im Kernel auf jeden n-ten Bildaufbau des
  Monitors (`D3DKMTWaitForVerticalBlankEvent`) statt im Treiber-V-Sync, der bei NVIDIA die CPU
  belastet. Gemessen auf einer GTX 1080 Ti bei 2560×1440 und 200 Hz (66,7 fps): rund 4 % eines
  CPU-Kerns statt 9,5 %.
- **Ruhen**: Verdeckt ein maximiertes oder Vollbild-Fenster den Monitor oder ist der PC
  gesperrt, zeichnet es nichts (0 % CPU) und läuft danach an derselben Stelle weiter.

Nicht getestet: Neustart des Explorers, Sperrbildschirm, der Autostart-Eintrag und andere
Grafikkarten als NVIDIA.

## Tests

Die Unit-Tests des Kerns prüfen die Invarianten aus dem Beweis:
- Die Anzahl der Punkte auf jeder Seite bleibt konstant.
- Im Modus „Balanced“ wird jeder Punkt besucht.
- Im Modus „Hull edge“ bleibt eine Seite leer.
- Eine Größenänderung erhält die Seiten.
- Sehr hohe Geschwindigkeiten führen zu keinem Hänger.
- Sehnen und Ringe entstehen bei jedem Treffer und verschwinden nach ihrer Lebensdauer.
- Alle Stile erzeugen gültiges JSON und haben eindeutige Namen.

```powershell
cargo test -p windmill-core                     # braucht einen nativen Linker (MSVC Build Tools)
```

Ohne MSVC Build Tools lassen sich die Tests als WASI-wasm unter Node ausführen:

```powershell
rustup target add wasm32-wasip1
cargo test -p windmill-core --release --target wasm32-wasip1 --no-run
node tools/run-wasi-tests.mjs <Pfad aus der Ausgabe des vorigen Befehls>
```

## Auf andere Plattformen übertragen

Eine Oberfläche hat vier Aufgaben:

1. Jeden Frame `step(dt)` aufrufen (`dt = 0` während der Pause).
2. Spur-Keile, Sehnen, Ringe, Linie, Punkte mit Aufleuchten und den Drehpunkt zeichnen.
   Farben, Größen und Effekte kommen aus dem gewählten `Style` (`STYLES`). Eine Oberfläche
   setzt jede Effekt-Art einmal um. `web/app.js` ist die Referenz-Umsetzung.
3. Für jedes hörbare `HitEvent` den Klang `render_note(instrument, note, sample_rate)`
   abspielen. Die Samples pro (Instrument, Note) zwischenspeichern, zum Zeitpunkt
   `event.time` innerhalb des Frames einplanen und mit `event.pan` im Stereobild platzieren.
4. Bei Größenänderung von Fenster oder Hintergrundbild `resize` aufrufen.

- **Rust-Hosts** (z. B. winit + wgpu/softbuffer oder macroquad für ein eigenständiges
  Programm, ein natives Hintergrundbild): direkt von `windmill-core` abhängen.
- **Hosts ohne Rust** (C, C++, C#, …): `windmill-ffi` als native Bibliothek bauen und
  `ffi/windmill.h` verwenden. Unter Windows braucht das die MSVC Build Tools.
- **Web-basierte Hintergrundbild-Programme**: können den Ordner `web/` unverändert
  übernehmen.

Die Koordinaten sind bildschirmartig (y zeigt nach unten), in der Einheit, die der Host
übergibt (meist Pixel).
