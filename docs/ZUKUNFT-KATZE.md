# Zukunftsplan: eine Katze auf dem Desktop

Eine Katze lebt auf dem Bildschirm. Sie läuft über die Taskleiste und über Fensterkanten,
schläft auf einem Fenster, das lange nicht bewegt wird, und wechselt zwischen den Monitoren.
Man kann mit ihr spielen, und sie hat ihren eigenen Kopf: Wer sie lange ignoriert, hat eine
beleidigte Katze. Optional kann sie mit KI „verstehen“, was passiert, und darauf reagieren.

Drei Grundsätze:

- **Sie bleibt im Hintergrund.** Die Katze ist Gesellschaft, keine Ablenkung. Sie hält sich am
  Rand auf, stört nie beim Arbeiten und drängt sich nicht auf (Abschnitt 4).
- **Sie darf mehr Leistung brauchen als das Hintergrundbild.** Lebendige Bewegung ist hier
  wichtiger als das letzte Prozent CPU (Abschnitt 3). Wenn sie nicht zu sehen ist, braucht sie
  trotzdem nichts.
- **Man kann mit ihr spielen, und sie merkt sich, wie man sie behandelt** (Abschnitte 5 und 6).

Dieses Dokument war der Plan. Umgesetzt ist er inzwischen; wie man die Katze benutzt, steht in
[KATZE.md](KATZE.md). Abweichungen vom Plan:

- Statt DirectComposition pro Monitor zeichnet ein eigener Software-Renderer (Crate
  `windmill-cat`, ohne Abhängigkeiten) in ein kleines Fenster genau um die Katze, das mit
  `UpdateLayeredWindow` gezeigt wird. Die Katze ist ein eigener Prozess (`--katze`), so bleibt
  das Hintergrundbild so sparsam wie vorher und läuft auch ohne sie.
- Der Körper ist ein 3D-Skelett aus weichen Formen, gezeichnet mit Fellmuster, Glanz und
  Schatten, statt eines 2D-Meshes; Skins als Sprite-Sheets gibt es nicht, dafür neun Fellarten
  und eine individuelle Zeichnung aus ihrem Samen.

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
- **Bildrate**: beim Spielen die volle Bildrate des Monitors (bis 144 Bilder/s), beim Laufen
  60, beim Atmen und Schwanzwedeln im Sitzen 30, im Schlaf 10 (langsames Atmen).

### Leistung: lieber lebendig als sparsam

Anders als das Hintergrundbild darf die Katze spürbar Leistung brauchen, damit sie sich echt
anfühlt:

- **Budget**: bis etwa 5 % eines CPU-Kerns und ein wenig GPU, solange sie wach ist und zu sehen
  ist. Das reicht für mehr Knochen im Skelett, weiche Verformung beim Laufen und Springen, ein
  Fell-Shader mit Glanz und Wind, Schatten auf Fenstern und Taskleiste und eine feinere Physik
  (Schwanz und Ohren als Federketten).
- **Null, wenn sie keiner sieht**: Bei Vollbild, Sperre, ausgeschaltetem Bildschirm und
  Remotedesktop wird nichts gezeichnet und nichts simuliert. Es gilt dieselbe Ruhe-Logik wie
  für das Hintergrundbild; beim Wiederkommen rechnet ein Timer die verstrichene Zeit nach.
- **Getrennt vom Hintergrundbild**: Die Katze bekommt ihr eigenes Budget. Das Hintergrundbild
  bleibt so sparsam wie bisher, auch wenn die Katze läuft. Im Akkubetrieb gelten die halben
  Werte.
- **Einstellbar**: „Qualität“ niedrig, mittel, hoch. Niedrig entspricht dem alten Plan (fast
  0 % im Sitzen), hoch nutzt das volle Budget.

## 4. Verhalten (ohne KI)

Ein **Utility-AI** wählt jede Sekunde, was die Katze am meisten „will“. Jede Tätigkeit hat
eine Bewertung aus Bedürfnissen (Energie, Neugier, Spieltrieb, Hunger nach Aufmerksamkeit) und
der Lage:

| Tätigkeit | steigt, wenn … |
|---|---|
| Auf der Taskleiste oder am Bildschirmrand dösen | nichts passiert (der Normalfall) |
| Auf der Titelleiste schlafen | ein Fenster lange still steht, Energie niedrig |
| Putzen, Strecken | nichts passiert |
| Mauszeiger beobachten | sich die Maus schnell bewegt, Spieltrieb hoch |
| Zum Spielen einladen | lange nicht gespielt, Spieltrieb hoch, der Mensch macht gerade Pause |
| Auf ein Fenster springen | ein neues Fenster erscheint, Neugier hoch |
| Zum anderen Monitor gehen | dort ist die Maus, oder dort lange nicht gewesen |
| Beim Tippen zusehen | viele Tasteneingaben (nur Häufigkeit, nie Inhalt), aus sicherem Abstand |
| Ein Fenster „anstupsen“ | Spieltrieb sehr hoch (nur eine Animation, das Fenster bleibt, wo es ist) |
| Schmollen | sie ist beleidigt (Abschnitt 6) |

Die Bedürfnisse ändern sich langsam über den Tag. Abends wird die Katze müder. Das macht sie
lebendig, ohne zufällig zu wirken.

### Im Hintergrund bleiben

Die Katze soll da sein, aber nicht stören. Die meiste Zeit döst, putzt oder beobachtet sie,
klein und am Rand:

- **Lieblingsplätze** sind Taskleiste, Bildschirmränder, freie Stellen des Desktops und die
  Titelleisten von Fenstern, die gerade nicht benutzt werden.
- **Nie über der Arbeit**: Sie setzt sich nicht über den Inhalt des aktiven Fensters, nicht
  über die Stelle, an der getippt wird, und nicht vor Videos. Kommt ein Fenster dorthin, wo sie
  liegt, steht sie auf und geht zur Seite.
- **Aus dem Weg gehen**: Nähert sich der Mauszeiger beim Arbeiten (Klicks, Tippen), weicht sie
  aus, statt ihn zu jagen. Jagen gibt es nur im Spiel (Abschnitt 5).
- **Leise Einladungen**: Will sie spielen, setzt sie sich in die Nähe der Maus, schaut hin und
  wedelt mit dem Schwanz, höchstens alle paar Stunden. Keine Gedankenblasen mitten in der
  Arbeit, kein Ton, keine Benachrichtigungen. Wer tippt oder in einem Spiel oder Video ist,
  wird gar nicht eingeladen.
- **Ganz verstecken**: ein Tastenkürzel (zum Beispiel Strg+Alt+K) schickt sie schlafen, bis man
  sie wieder ruft. Das zählt nicht als Ignorieren.

Wichtig: Die Katze **verändert nichts**. Sie verschiebt keine Fenster, klickt nichts an und
liest keine Inhalte. Alles, was nach „Spielen mit Fenstern“ aussieht, ist Animation.

## 5. Mit der Katze spielen

Gespielt wird mit der Maus. Die Katze ist nur dort anklickbar, wo sie selbst ist (Abschnitt 1),
sonst gehen alle Klicks wie gewohnt an die Fenster.

- **Spiel beginnen**: die Katze anklicken, ihre Einladung annehmen (auf sie zugehen und
  klicken) oder „Spielen“ im Tray-Menü. Ein Klick irgendwo anders, Tippen oder 30 Sekunden
  ohne Bewegung beenden das Spiel. Die Katze geht dann zurück an ihren Platz.
- **Feder**: Im Spiel hängt eine Feder am Mauszeiger. Die Katze schleicht sich an, duckt sich,
  wackelt mit dem Hinterteil und springt. Schnelle Zickzacks machen sie wild, langsames Ziehen
  vor ihrer Nase macht sie neugierig.
- **Laserpunkt**: ein roter Punkt statt der Feder. Die Katze jagt ihn über Fensterkanten und
  bis auf den anderen Monitor. Ab und zu „fängt“ sie ihn, sonst wird sie frustriert, wie echte
  Katzen bei Laserpointern.
- **Ball werfen**: die Katze mit gedrückter Maustaste ziehen und loslassen wirft einen Ball in
  die Richtung. Er prallt mit der Physik aus Abschnitt 3 an Fensterkanten und der Taskleiste
  ab, die Katze rennt hinterher und bringt ihn manchmal zurück.
- **Streicheln**: den Zeiger langsam über ihren Rücken bewegen. Sie schnurrt, macht einen
  Buckel, rollt sich vielleicht auf den Rücken. Am Bauch kraulen kann gut gehen oder mit einem
  Pfotenhieb enden, je nach Laune.
- **Leckerli**: im Tray-Menü, höchstens ein paar am Tag. Hilft beim Versöhnen (Abschnitt 6),
  ersetzt aber das Spielen nicht.

Die Katze hat dabei eigene Vorlieben, die mit der Zeit entstehen (zum Beispiel lieber Feder
als Laser) und gespeichert werden. Nach einem langen Spiel ist sie müde und schläft eine Weile.

## 6. Stimmung: Zuneigung und beleidigt sein

Die Katze merkt sich, wie man mit ihr umgeht. Zwei Werte, die gespeichert werden und einen
Neustart überstehen:

- **Zuneigung** (0 bis 100): steigt durch Spielen, Streicheln und angenommene Einladungen,
  sinkt sehr langsam. Hohe Zuneigung macht sie verschmuster und mutiger: Sie schläft näher am
  Mauszeiger und lädt öfter ein.
- **Gekränkt** (0 bis 100): steigt, wenn sie ignoriert wird, und sinkt durch Zuwendung.

**Was als Ignorieren zählt**: eine Einladung, auf die keine Reaktion kommt, und lange Zeit ohne
jedes Spielen. Gezählt wird nur Zeit, in der sie sichtbar ist und man am Rechner ist. Ausgeschaltet,
gesperrt, im Vollbild, beim Spielen eines Spiels oder mit „verstecken“ zählt nichts. Ein
langer Arbeitstag ohne Pause macht sie also nicht beleidigt, nur verpasste Einladungen in den
Pausen.

**Stufen**, jede sichtbar, aber nie im Weg:

| Stufe | wann (ungefähr) | so zeigt sie es |
|---|---|---|
| Leicht verstimmt | zwei, drei ignorierte Einladungen | dreht sich weg, Schwanz zuckt, lädt seltener ein |
| Beleidigt | einen Tag lang ignoriert | sitzt mit dem Rücken zum Mauszeiger, Ohren angelegt, reagiert beim ersten Spielversuch nicht, ein kurzes „Hmpf“ |
| Schmollt | mehrere Tage ignoriert | zieht sich auf den anderen Monitor oder an den Rand der Taskleiste zurück, putzt sich demonstrativ, lässt sich erst nach mehreren Versuchen streicheln |

**Versöhnen**: dranbleiben. Spielen, Streicheln oder ein Leckerli senken die Kränkung
schrittweise. Erst zeigt sie sich gnädig (schaut hin, kommt ein Stück näher), dann ist alles
vergessen, oft mit besonders viel Schnurren. Je höher die Zuneigung, desto schneller verzeiht
sie.

**Grenzen**, damit es Spaß bleibt und kein schlechtes Gewissen macht:

- Beleidigt sein ist nur Körpersprache. Keine Meldungen, keine Vorwürfe in Textform (auch nicht
  über die KI), kein Ton im Vordergrund, und sie blockiert nie etwas.
- Höchstens „schmollt“. Sie läuft nicht weg und verschwindet nicht für immer.
- Eine Einstellung „Empfindlichkeit“: aus, gelassen, normal, Diva. Bei „aus“ ist sie nie
  beleidigt.
- Nach einer langen Abwesenheit (Urlaub, PC tagelang aus) freut sie sich einfach, dass man
  wieder da ist.

## 7. Mit KI (optional, ausdrücklich einzuschalten)

Drei Stufen, jede einzeln abschaltbar:

1. **Lokal, ohne Bildschirminhalt**: ein kleines Sprachmodell auf dem eigenen Rechner
   (zum Beispiel über Ollama) bekommt nur Metadaten: Uhrzeit, wie lange die Pause schon geht,
   welches Programm im Vordergrund ist (nur der Name). Daraus entstehen Stimmungen und, nur in
   Pausen, gelegentlich kleine Gedankenblasen („Schon drei Stunden im Editor … Pause?“). Das
   ist billig, und nichts verlässt den Rechner.
2. **Lokal, mit Bildschirmausschnitt**: ein lokales Bildmodell sieht auf Wunsch einen
   verkleinerten Ausschnitt rund um die Katze und kann darauf reagieren, zum Beispiel einem
   Ball im Video hinterherschauen. Auch hier verlässt nichts den Rechner.
3. **Cloud (zum Beispiel Claude)**: Gespräche mit der Katze im Tray-Menü und eine
   Persönlichkeit, die sich an frühere Tage erinnert. Bildschirminhalte werden dabei nie
   gesendet. Es braucht einen eigenen API-Schlüssel, und jede Anfrage ist im Log sichtbar.

Grundsätze für alle Stufen: aus als Standard, klar sichtbar, wenn etwas analysiert wird, keine
Tastatureingaben und keine Fenstertexte, harte Grenzen für CPU, GPU und Anfragen pro Stunde.
Die KI ändert nur Gewichte im Utility-AI und färbt die Stimmung. Bewegung und Physik bleiben
deterministisch, und auch mit KI macht die Katze nie Vorwürfe in Worten, wenn sie beleidigt ist.

## 8. Ton

Leises Schnurren beim Streicheln, ein „Mrrp“ beim Aufwachen, Gurren und kleine Sprünge im
Spiel, ein kurzes „Hmpf“, wenn sie beleidigt ist. Alles leise und selten, damit sie im
Hintergrund bleibt. Das läuft über den vorhandenen Mischer und gehorcht denselben
Ton-Bedingungen wie der Rest, also stumm bei Vollbild, wenn andere Programme Ton abspielen und
so weiter. Außerhalb des Spiels gibt es Töne nur, wenn man sie ausdrücklich einschaltet.

## 9. Schritte

1. **Overlay-Ebene**: durchsichtige DirectComposition-Fenster pro Monitor, Klicks gehen
   hindurch; zum Test ein Kreis, der der Maus folgt. Messen: 0 % bei Vollbild und Sperre,
   CPU-Budget im Wachzustand einhalten.
2. **Weltkarte**: Plattformen aus Fenstern und Taskleiste, Debug-Ansicht als Linien.
3. **Physik und Wegfindung**: ein Rechteck läuft, springt, fällt, wechselt den Monitor.
4. **Katze**: Skelett, Fell-Shader, Animationen (laufen, springen, sitzen, schlafen, putzen,
   anschleichen, jagen, Rücken zudrehen, schmollen).
5. **Utility-AI**: Bedürfnisse, Tagesrhythmus, Lieblingsplätze am Rand, Ausweichen beim
   Arbeiten.
6. **Spielen**: Hit-Test auf der Katze, Feder, Laserpunkt, Ball mit Physik, Streicheln.
7. **Stimmung**: Zuneigung und Kränkung, gespeichert; Einladungen, Stufen, Versöhnen.
8. **Einstellungen**: Größe, Fellfarbe und Skin, Qualität, Empfindlichkeit, auf welchen
   Monitoren, Ton, Tastenkürzel zum Verstecken.
9. **KI-Stufen 1 bis 3**, jeweils mit eigenem Schalter und Datenschutz-Hinweis.

## 10. Risiken

- **Spiele und Anti-Cheat**: Fenster ganz oben stören manche Spiele. Im Vollbild verschwindet
  die Katze deshalb ganz, das Fenster wird versteckt und nicht nur leer gezeichnet.
- **Bildschirmaufnahmen**: Die Katze erscheint in Screenshots und Bildschirmfreigaben. Abhilfe
  schafft `SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE)` als Option.
- **Barrierefreiheit**: nie über Dialogen der Benutzerkontensteuerung oder dem Sperrbildschirm.
  Das ist durch die Desktop-Trennung ohnehin so.
