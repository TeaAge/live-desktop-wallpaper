# Windmühle – Wallpaper Engine für Windows

Ein natives Live-Hintergrundbild für Windows, geschrieben in Rust: Es zeichnet hinter die
Desktop-Symbole, ohne Ton und ohne Browser. Einzige Fremdbibliothek ist der H.265-Parser aus
cros-codecs. Es zeigt Simulationen
(zuerst die Windmühle aus der IMO 2011, Aufgabe 2), Videos, Bilder und GIFs. Wallpapers
aus Wallpaper Alive werden automatisch gefunden und abgespielt.

Dieser Branch enthält nur die Wallpaper-Engine (`core/` und `wallpaper/`). Die
Browser-Debug-Ansicht, die C-Schnittstelle und die alte Maschinencode-Version liegen auf
`main`.

**Herunterladen:** `Windmuehle.exe` aus den
[Releases](https://github.com/TeaAge/windmill/releases/latest) laden, doppelklicken,
„Starten“.

```
core/       windmill-core       reines Rust: Simulation, Stile (keine Abhängigkeiten, kein unsafe)
wallpaper/  windmill-wallpaper  das Programm: Hintergrund-Fenster, Szenen, Launcher, Installation
            app.rs        Hintergrund-Ebene, Bildtakt, Tray-Menü, Szenenwechsel
            video.rs      Videos: Media Foundation + D3D11 (Hardware-Dekodierung)
            dxva.rs       eigener HEVC-Decoder auf der GPU (D3D11/DXVA)
            mp4.rs        MP4-Leser für HEVC-Spuren
            picture.rs    Bilder und GIFs: WIC
            render.rs     OpenGL-Zeichnen (Windmühle, Bilder)
            library.rs    Hintergründe finden (Wallpaper Alive über Steam, eigene Dateien)
            launcher.rs   Einstellungsfenster
            install.rs    Einrichten, Autostart, Deinstallieren
            progress.rs   Fortschrittsanzeige der Windmühle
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

### Hintergründe: Simulation, Videos, Bilder, GIFs

Unter „Hintergrund“ (Einstellungsfenster und Tray-Menü) steht neben der Windmühle alles, was
die Engine findet:

- **Wallpaper Alive**: Die Wallpapers aus dem Steam Workshop werden automatisch gefunden
  (Steam-Bibliotheken aus `libraryfolders.vdf`, Ordner `workshop/content/2003310`, Titel aus
  `info.json`). Sie werden dort abgespielt, wo sie liegen, nichts wird kopiert.
- **Andere Datei …**: jedes Video, Bild oder GIF auf dem Rechner.

| Art | Weg | Gemessen bei 2560×1440 (CPU eines Kerns) |
|---|---|---|
| Video (MP4/H.264, WebM/VP9, …) | Media Foundation, Hardware-Dekodierung über D3D11, Bild bleibt auf der GPU bis in die Swapchain | 1080p ~2 %, 4K60 ~9–14 % |
| Video HEVC/H.265 (MP4) | eigener Decoder: der H.265-Hardware-Decoder der Grafikkarte direkt über D3D11/DXVA, ohne Windows-Erweiterung | 4K30 ~6 % |
| GIF | WIC dekodiert einmal, jedes Einzelbild liegt als Textur auf der GPU, ein hochauflösender Timer weckt nur zum nächsten Bild | ~0,8 % |
| Bild (PNG, JPEG, …) | WIC, einmal gezeichnet | ~0,2 % |
| Windmühle | Rust-Kern, OpenGL | ~5 % |

Videos laufen immer ohne Ton und pausieren, solange der Desktop verdeckt ist. „Füllen“
schneidet Ränder ab, „Einpassen“ zeigt das ganze Bild mit schwarzen Balken. Kann eine Datei
nicht abgespielt werden, zeigt die Engine die Windmühle und nennt den Grund im Tooltip.

**HEVC ohne Windows-Erweiterung:** Windows spielt H.265 nur mit der „HEVC Video Extension“ aus
dem Store, die es kostenlos nicht überall gibt. Deshalb hat die Engine einen eigenen Weg wie
Chrome: `mp4.rs` liest den Container, der H.265-Parser aus
[cros-codecs](https://github.com/chromeos/cros-codecs) (ChromeOS, BSD-3-Clause, ohne seine
Linux-Backends nur mit `log` als Abhängigkeit) liest Parameter-Sets und Slice-Header und
rechnet die Bildreihenfolge, `dxva.rs` führt den Referenzbildpuffer (H.265 8.3.2) und gibt jedes
Bild im DXVA-Kurzformat an den Hardware-Decoder. Der Video-Prozessor der GPU skaliert und
wandelt direkt in die Swapchain; kein Bild geht über die CPU. Alle 40 Wallpaper-Alive-Wallpapers
auf dem Testrechner laufen.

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
| `--szene X` | X zeigen statt des eingestellten Hintergrunds: `windmuehle` oder eine Video-, Bild- oder GIF-Datei (mit `--fenster` zum Testen) |
| `--fenster` | in einem normalen Fenster statt als Hintergrund (Tasten `1`–`9`, `←` `→`, Leertaste, `R`, `Esc`, Rechtsklick = Menü) |
| `--beenden` | laufendes Hintergrundbild beenden, das normale Hintergrundbild kommt zurück |
| `--stil N` | mit Stil N starten |
| `--screenshot DATEI --frames N --vorlauf S` | S Sekunden vorsimulieren, nach N Bildern als BMP speichern und beenden |
| `--diagnose` | ins Protokoll schreiben, welche Fenster den Desktop verdecken würden |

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

So funktioniert es:
- **Ebene hinter den Symbolen**: Die Nachricht `0x052C` an `Progman` teilt den Desktop in eine
  `WorkerW`-Ebene für das Hintergrundbild und eine für die Symbole. Das Fenster wird ein Kind
  der ersten. Nach einem Neustart des Explorers bindet es sich selbst wieder an.
- **Zeichnen**: `wallpaper/src/mesh.rs` macht aus Simulation und Stil Dreiecke (reines Rust,
  für andere Grafik-APIs wiederverwendbar), `render.rs` zeichnet sie mit OpenGL 1.1 und 4x
  MSAA. Alle 9 Stile kommen unverändert aus dem Kern.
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
cargo +stable-x86_64-pc-windows-gnu test -p windmill-core -p windmill-wallpaper --release
```

