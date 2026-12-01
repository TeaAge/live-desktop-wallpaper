# Windmühle

Animation des Windmühlen-Prozesses aus der IMO 2011, Aufgabe 2. Wenn die Linie einen Punkt
trifft, ertönt ein Klang. Die gesamte Logik steckt in einem plattformunabhängigen Rust-Kern.
Die Browser-Seite dient nur zum Debuggen. Derselbe Kern soll später auch andere Oberflächen
antreiben, etwa ein Desktop-Programm oder ein Hintergrundbild.

![Debug-Ansicht](docs/viewer.jpg)

> Die frühere Version in handgeschriebenem x86-64-Maschinencode liegt jetzt in
> [`maschinencode/`](maschinencode/). Der alte Stand des Repos ist außerdem mit dem Tag
> `maschinencode-v1` markiert.

```
core/   windmill-core  reines Rust: keine Abhängigkeiten, kein unsafe, kein I/O
        sim.rs    exakte, ereignisgesteuerte Simulation, Startmodi, Spur, Treffer-Ereignisse
        audio.rs  Pentatonik-Notenzuordnung und additiver Synthesizer (Pluck/Glocke/Marimba/Klick)
        theme.rs  Farben und Größen als Daten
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

Tasten: `Leertaste` Pause · `N` zum nächsten Drehpunktwechsel · `R` neuer Seed ·
`H` Einstellungen ein/aus · `M` Ton aus · `Shift`+Klick fügt einen Punkt hinzu.

Im Einstellungsmenü lassen sich Punktanzahl, Geschwindigkeit, Drehrichtung, Startlinie,
Seed, Klang (an/aus, Instrument, Lautstärke, max. Klänge pro Sekunde) und Spurlänge
einstellen. Dazu kommen Debug-Overlays: Punkte nach Seite einfärben und Drehpunkt-Zähler
anzeigen.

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
2. Spur-Keile (additiv), Linie, Punkte mit Aufleuchten und den Drehpunkt zeichnen. Farben und
   Größen kommen aus `Theme`.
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
