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
