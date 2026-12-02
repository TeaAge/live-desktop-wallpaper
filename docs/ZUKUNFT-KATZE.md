# Zukunftsplan: eine Katze auf dem Desktop

Eine Katze lebt auf dem Bildschirm. Sie läuft über die Taskleiste und über Fensterkanten,
spielt mit dem Mauszeiger, schläft auf einem Fenster, das lange nicht bewegt wird, und wechselt
zwischen den Monitoren. Optional kann sie mit KI „verstehen“, was passiert, und darauf
reagieren. Sie soll so sparsam sein wie der Rest der Windmühle: im Ruhezustand nahe 0 % CPU.

Dieses Dokument ist ein Plan, noch keine Umsetzung.

## 1. Wo die Katze lebt

Die Hintergrund-Ebene der Engine liegt **hinter** den Fenstern. Eine Katze, die auf Fenstern
sitzt, muss aber **vor** ihnen sein. Deshalb bekommt sie eine eigene Ebene:

- Ein randloses Fenster pro Monitor, `WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW |
  WS_EX_NOACTIVATE | WS_EX_TOPMOST`. Es ist durchsichtig, Klicks gehen hindurch, und es
  erscheint nicht in der Taskleiste und nicht bei Alt+Tab.
- Gezeichnet wird mit DirectComposition und einer Swapchain mit Alphakanal
  (`DXGI_ALPHA_MODE_PREMULTIPLIED`), auf demselben D3D11-Gerät wie die Engine. Neu gezeichnet
  wird nur der kleine Bereich um die Katze, nicht der ganze Monitor.
- Will die Katze angeklickt werden („streicheln“), wird `WS_EX_TRANSPARENT` nur in ihrem
  Umriss aufgehoben. Ein Hit-Test pro Mausbewegung prüft, ob der Zeiger auf ihr liegt.
- Im Vollbild (Spiele, Videos) versteckt sich die Katze oder schläft in einer Ecke. Dafür
  reicht die vorhandene Verdeckt-Erkennung.

## 2. Die Welt, wie die Katze sie sieht

Einmal pro Sekunde, und sofort bei Fenster-Ereignissen (`SetWinEventHook` gibt es schon),
entsteht eine einfache Karte aus Plattformen:

- **Taskleiste**: Boden auf jedem Monitor.
- **Fenster**: ihre Oberkante als Plattform (Titelleiste), Seitenkanten zum Hochklettern. Die
  Z-Reihenfolge entscheidet, welche Kante sichtbar ist. Verdeckte Teile werden aus der Karte
  geschnitten, mit denselben Regionen wie die Verdeckt-Erkennung.
- **Monitorgrenzen**: Übergänge zu Nachbarmonitoren gelten als Wege, wenn die Monitore
  nebeneinander liegen (aus `EnumDisplayMonitors`). Bei verschiedenen Höhen springt die Katze.
- **Mauszeiger**: Spielzeug. Die Position kommt aus `GetCursorPos`, abgefragt nur, solange die
  Katze wach ist.

Fenster bewegen sich: Steht die Katze auf einem Fenster, das verschoben wird, fährt sie mit.
Wird es geschlossen oder minimiert, fällt sie mit einer kleinen Schreck-Animation.

## 3. Bewegung und Animation

- **Physik**: einfache 2D-Physik in Rust (Schwerkraft, Sprungparabeln, Landepunkt
  vorausberechnet). Dafür ist keine Bibliothek nötig.
- **Wegfindung**: Graph über die Plattformen (Kanten: laufen, springen, klettern, fallen),
  A* zum Ziel. Neu berechnet wird nur, wenn sich die Karte ändert.
- **Animation**: Skelett-Animation (Knochen mit Gelenkwinkeln) statt vieler Einzelbilder. Das
  braucht wenig Speicher, ist flüssig in jeder Größe und lässt Kopf und Schwanz unabhängig
  reagieren, etwa wenn der Kopf dem Mauszeiger folgt. Gezeichnet wird mit dem vorhandenen
  Mesh-System als weiche, antialiasierte Formen. Als zweiter Weg gehen Sprite-Sheets für
  eigene „Katzen-Skins“.
- **Bildrate**: 60 fps nur bei Bewegung, 10 fps beim Atmen im Sitzen, 0 im Schlaf (nur ein
  Timer für das nächste Aufwachen).

## 4. Verhalten (ohne KI)

Ein **Utility-AI** wählt jede Sekunde, was die Katze am meisten „will“. Jede Tätigkeit hat
eine Bewertung aus Bedürfnissen (Energie, Neugier, Spieltrieb, Hunger nach Aufmerksamkeit) und
der Lage:

| Tätigkeit | steigt, wenn … |
|---|---|
| Mauszeiger jagen | sich die Maus schnell bewegt, Spieltrieb hoch |
| Auf ein Fenster springen | ein neues Fenster erscheint, Neugier hoch |
| Auf der Titelleiste schlafen | ein Fenster lange still steht, Energie niedrig |
| Putzen, Strecken | nichts passiert |
| Zum anderen Monitor gehen | dort ist die Maus, oder dort lange nicht gewesen |
| Beim Tippen zusehen | viele Tasteneingaben (nur Häufigkeit, nie Inhalt) |
| Ein Fenster „anstupsen“ | Spieltrieb sehr hoch (nur eine Animation, das Fenster bleibt, wo es ist) |

Die Bedürfnisse ändern sich langsam über den Tag. Abends wird die Katze müder. Das macht sie
lebendig, ohne zufällig zu wirken.

Wichtig: Die Katze **verändert nichts**. Sie verschiebt keine Fenster, klickt nichts an und
liest keine Inhalte. Alles, was nach „Spielen mit Fenstern“ aussieht, ist Animation.

## 5. Mit KI (optional, ausdrücklich einzuschalten)

Drei Stufen, jede einzeln abschaltbar:

1. **Lokal, ohne Bildschirminhalt**: ein kleines Sprachmodell auf dem eigenen Rechner
   (zum Beispiel über Ollama) bekommt nur Metadaten: Uhrzeit, wie lange die Pause schon geht,
   welches Programm im Vordergrund ist (nur der Name). Daraus entstehen gelegentlich kleine
   Gedankenblasen („Schon drei Stunden im Editor … Pause?“) und Stimmungen. Das ist billig,
   und nichts verlässt den Rechner.
2. **Lokal, mit Bildschirmausschnitt**: ein lokales Bildmodell sieht auf Wunsch einen
   verkleinerten Ausschnitt rund um die Katze und kann darauf reagieren, zum Beispiel einem
   Ball im Video hinterherschauen. Auch hier verlässt nichts den Rechner.
3. **Cloud (zum Beispiel Claude)**: Gespräche mit der Katze im Tray-Menü und eine
   Persönlichkeit, die sich an frühere Tage erinnert. Bildschirminhalte werden dabei nie
   gesendet. Es braucht einen eigenen API-Schlüssel, und jede Anfrage ist im Log sichtbar.

Grundsätze für alle Stufen: aus als Standard, klar sichtbar, wenn etwas analysiert wird, keine
Tastatureingaben und keine Fenstertexte, harte Grenzen für CPU, GPU und Anfragen pro Stunde.
Die KI ändert nur Gewichte im Utility-AI. Bewegung und Physik bleiben deterministisch und
sparsam.

## 6. Ton

Leises Schnurren beim Streicheln, ein „Mrrp“ beim Aufwachen. Das läuft über den vorhandenen
Mischer und gehorcht denselben Ton-Bedingungen wie der Rest, also stumm bei Vollbild, wenn
andere Programme Ton abspielen und so weiter.

## 7. Schritte

1. **Overlay-Ebene**: durchsichtige DirectComposition-Fenster pro Monitor, Klicks gehen
   hindurch; zum Test ein Kreis, der der Maus folgt. Messen: CPU im Ruhezustand ≈ 0.
2. **Weltkarte**: Plattformen aus Fenstern und Taskleiste, Debug-Ansicht als Linien.
3. **Physik und Wegfindung**: ein Rechteck läuft, springt, fällt, wechselt den Monitor.
4. **Katze**: Skelett, Animationen (laufen, springen, sitzen, schlafen, putzen, jagen).
5. **Utility-AI**: Bedürfnisse, Tagesrhythmus, Reaktion auf Maus und Fenster.
6. **Einstellungen**: Größe, Fellfarbe und Skin, Aktivität, auf welchen Monitoren, Ton.
7. **KI-Stufen 1 bis 3**, jeweils mit eigenem Schalter und Datenschutz-Hinweis.

## 8. Risiken

- **Spiele und Anti-Cheat**: Fenster ganz oben stören manche Spiele. Im Vollbild verschwindet
  die Katze deshalb ganz, das Fenster wird versteckt und nicht nur leer gezeichnet.
- **Bildschirmaufnahmen**: Die Katze erscheint in Screenshots und Bildschirmfreigaben. Abhilfe
  schafft `SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE)` als Option.
- **Barrierefreiheit**: nie über Dialogen der Benutzerkontensteuerung oder dem Sperrbildschirm.
  Das ist durch die Desktop-Trennung ohnehin so.
