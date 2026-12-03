# Die Katze auf dem Desktop

![Ein paar ihrer Haltungen](katze.png)

Eine kleine Katze lebt auf dem Bildschirm. Sie läuft über die Taskleiste und über die
Titelleisten der Fenster, klettert an Fensterkanten hoch, schläft auf Fenstern, die lange still
stehen, und wechselt zwischen den Monitoren. Man kann mit ihr spielen, sie streicheln und ihr
Leckerli geben, und sie merkt sich, wie man mit ihr umgeht. Auf Wunsch bekommt sie eine KI
dazu (Abschnitt „Mit KI“); ohne KI ist sie genauso lebendig.

Der Plan, aus dem sie entstanden ist, steht in [ZUKUNFT-KATZE.md](ZUKUNFT-KATZE.md).

## Aussehen: Pixel-Art

Sie trägt die Pixel-Art des [Pet Cats Pack](https://luizmelo.itch.io/pet-cat-pack) von
LuizMelo (CC0, `cat/assets/petcats`): sechs Katzen mit Streifen fürs Laufen, Rennen, Sitzen,
Hinlegen, Schlafen, Putzen, Kratzen, Strecken und Miauen. Ihr Verhalten bleibt ihr eigenes und
wählt jeweils den passenden Streifen; vergrößert wird ohne Glätten. Jedes Fell im Menü ist
eine der sechs Katzen mit leicht verschobenen Farben. `aussehen=fell` in `katze.ini` holt die
gezeichnete Katze mit Fell zurück.

## Besuch

Alle 25 bis 70 Minuten kommt eine andere Katze aus dem Pack für ein paar Minuten vorbei,
mit eigenem Charakter, und verschwindet dann wieder. Sie ist scheu: Klicks gehen durch sie
hindurch. `besuch=aus` in `katze.ini` schaltet das ab.

## Das Katzenhaus

Unter den Hintergründen gibt es das **Katzenhaus**: ein Pixel-Zimmer mit Fenster (Himmel nach
Uhrzeit, nachts dunkel mit Lampenlicht), Kratzbaum und drei kleinen Häusern. Zwei bis vier der
sechs Katzen sind unterwegs, laufen, schlafen, putzen sich und springen auf den Kratzbaum; ab
und zu geht eine durch eine Tür nach Hause und eine andere kommt heraus. Ein Klick auf eine
Katze lässt sie miauen, ein Klick auf den Boden ruft die nächste wache Katze herbei.

## Living in the cat house

When the cat house is active and **Live in the cat house** is enabled, the desktop cat can join the room as one of its cats. Her desktop window is hidden while she is represented in the scene; her mood, memory, menu, treats, and AI continue to run in the cat process. The setting is stored as `katzenhaus=an` or `katzenhaus=aus` in `katze.ini` and is on by default.

The **Hide from screen capture** setting only applies to the desktop cat window. While she is drawn as part of the cat house wallpaper, that setting cannot exclude her from screenshots or screen sharing.

## Starten und beenden

Die Katze ist ein eigener Prozess derselben `Windmuehle.exe` und läuft unabhängig vom
Hintergrundbild, also auch ohne es:

- **Einstellungsfenster** der Windmühle, Reiter **System**: „Katze auf dem Desktop“.
- **Menü der Windmühle** im Infobereich: „Katze auf dem Desktop“.
- **Befehlszeile**: `Windmuehle.exe --katze` startet sie (läuft sie schon, kommt sie zum
  Mauszeiger), `Windmuehle.exe --katze --beenden` schickt sie weg.

Sie hat ihr eigenes Symbol im Infobereich, einen Katzenkopf in ihrer Fellfarbe. Ein Klick
darauf (oder ein Rechtsklick auf sie selbst) öffnet ihr Menü. Dort stehen auch „Mit Windows
starten“ und „Beenden“. Beim Beenden speichert sie, was sie sich gemerkt hat.

Beim ersten Start bekommt sie einen Namen und einen eigenen Charakter: Temperament, Neugier,
Spieltrieb, wie verschmust und wie mutig sie ist, wie gesprächig, wie schnell sie verzeiht,
welches Spielzeug sie mag, dazu ihre Proportionen und die Zeichnung ihres Fells. Alles kommt
aus einer Zufallszahl (`samen` in `katze.ini`). „Eine andere Katze …“ im Menü holt eine
neue.

## Was sie tut

Jede Sekunde wägt sie ab, was sie gerade am meisten will (Utility-AI). Dahinter stehen
Bedürfnisse, die sich langsam über den Tag ändern (Energie, Lust zu spielen, Wunsch nach
Aufmerksamkeit), ihr Charakter, die Tageszeit und was auf dem Bildschirm passiert:

- dösen und schlafen, am liebsten auf der Taskleiste, am Rand oder auf einem Fenster, das
  lange nicht bewegt wurde; abends wird sie müder,
- sich putzen, strecken, gähnen, umschauen,
- den Bildschirm erkunden, auf neue Fenster springen, den Monitor wechseln,
- dir beim Tippen zusehen, aus sicherem Abstand,
- jagen und herumrasen, wenn sie zu viel Energie hat,
- zum Spielen einladen, aber nur in Pausen und höchstens alle paar Stunden,
- dich begrüßen, wenn du nach einer Weile zurückkommst,
- schmollen, wenn sie beleidigt ist.

Damit sich nichts wiederholt, wird eine Tätigkeit, die sie gerade erst gemacht hat, für eine
Weile weniger reizvoll, und jede Ausführung ist anders: Wege, Pausen, Blicke, Schwanz- und
Ohrenbewegungen, Blinzeln, Atmen und kleine Zuckungen im Traum entstehen jedes Mal neu aus
Federn, Zufall und ihrer Stimmung. Laufen, Traben, Galopp und Anschleichen haben eigene
Gangarten, deren Schrittlänge zum Tempo passt.

Sie bleibt im Hintergrund: Sie setzt sich nie über die Arbeit, weicht dem Mauszeiger aus,
solange gearbeitet wird, und lässt sich beim Tippen nicht anklicken; Klicks gehen dann durch
sie hindurch. Steht sie auf einem Fenster, das verschoben wird, fährt sie mit. Wird es
geschlossen oder minimiert, fällt sie und fängt sich.

Sie **verändert nichts**: Sie verschiebt keine Fenster, klickt nichts an und liest keine
Inhalte. Von der Tastatur weiß sie nur, *wann* zuletzt eine Taste gedrückt wurde, nie welche.

## Mit ihr spielen

Ist der Mauszeiger kurz ruhig über ihr, kann man sie anklicken:

- **Anklicken** beginnt ein Spiel (meist mit der Federangel, manchmal mit ihrem
  Lieblingsspielzeug).
- **Streicheln**: den Zeiger langsam über sie bewegen, ohne zu klicken. Sie schnurrt,
  macht einen Buckel oder rollt sich, je nach Laune und Stelle.
- **Hochheben**: mit gedrückter Taste ziehen. Sie baumelt und landet beim Loslassen.
- **Spielen** im Menü: Federangel, Laserpunkt oder Ball. Die Feder hängt am Zeiger, der
  Laserpunkt ist der Zeiger, den Ball kann man greifen und werfen; er prallt an Fenstern
  und der Taskleiste ab. Tippen, ein Klick daneben oder eine Weile ohne Bewegung beenden das
  Spiel.
- **Leckerli geben** (vier am Tag) und **Rufen** im Menü.
- **Ins Körbchen schicken** (Strg+Alt+K) versteckt sie, bis man sie ruft. Das zählt nicht
  als Ignorieren.

Mit der Zeit bekommt sie Vorlieben, etwa lieber Laser als Feder.

## Stimmung

Sie hat **Zuneigung** und **Kränkung**, die einen Neustart überstehen. Gespielt, gestreichelt
und angenommene Einladungen machen sie anhänglicher. Wer ihre Einladungen in Pausen lange
übergeht, hat eine Katze, die erst etwas verstimmt ist, dann beleidigt (Rücken zum Zeiger,
Ohren angelegt, der erste Spielversuch wird übergangen) und schließlich schmollt (zieht sich
zurück und putzt sich demonstrativ). Spielen, Streicheln und Leckerli versöhnen sie wieder.

Gezählt wird nur Zeit, in der sie zu sehen ist und jemand am Rechner sitzt. Ein langer
Arbeitstag ohne Pause macht sie nicht beleidigt, und nach einem Urlaub freut sie sich einfach.
Beleidigt sein ist immer nur Körpersprache: keine Meldungen, keine Vorwürfe, auch nicht mit
KI. Die **Empfindlichkeit** (nie beleidigt, gelassen, normal, Diva) steht im Menü.

## Ton

Synthetisierte Laute, ohne Aufnahmen: Miauen, Gurren, Schnurren, das Schnattern beim Anblick
eines Ziels und ein kurzes „Hmpf“. Beim Spielen ist Ton an, sonst nur, wenn man ihn unter
Einstellungen → Töne einschaltet. Er kommt von der Seite, auf der sie ist, und ist stumm,
solange ein anderes Programm Ton abspielt.

## Leistung

Gezeichnet wird in ein kleines durchsichtiges Fenster genau um die Katze
(`UpdateLayeredWindow`), nicht über den ganzen Bildschirm. In Pixel-Art braucht sie gut 1 %
eines Kerns: 30 Bilder/s in Bewegung, 12 im Sitzen, 6 im Schlaf. Die gezeichnete Katze mit Fell
läuft mit bis zu 60 Bilder/s und braucht deutlich mehr. Im Vollbild,
bei gesperrtem oder ausgeschaltetem Bildschirm und im Remotedesktop ist sie unsichtbar und
rechnet fast nichts.

## Einstellungen

Das Menü an ihrem Symbol hat alle wichtigen Einstellungen. Sie stehen in
`%APPDATA%\Windmill\katze.ini` und werden übernommen, sobald die Datei gespeichert ist
(„Einstellungsdatei öffnen“ im Menü).

| Schlüssel | Werte | Bedeutung |
|---|---|---|
| `name` | Text | ihr Name |
| `groesse` | `0.75`, `1`, `1.35`, `1.8` | klein, normal, groß, sehr groß |
| `fell` | `0` bis `8` | getigert braun, getigert grau, rot getigert, schwarz, Smoking, dreifarbig, Siam, grau-blau, getigert mit Weiß |
| `samen` | Zahl | ihr Charakter und Aussehen |
| `empfindlichkeit` | `aus`, `gelassen`, `normal`, `diva` | wie schnell sie beleidigt ist |
| `spieltoene` / `toene` | `an`, `aus` | Ton beim Spielen / auch sonst |
| `lautstaerke` | `0` bis `1` | |
| `qualitaet` | `sparsam`, `normal`, `hoch` | Bildrate |
| `monitore` | `alle`, `haupt` | wo sie leben darf |
| `aufnahmen` | `zeigen`, `verstecken` | in Screenshots und Bildschirmfreigaben verstecken |
| `tastenkuerzel` | `an`, `aus` | Strg+Alt+K |
| `ki_…` | | siehe unten |

Weitere Dateien im selben Ordner: `katze-gedaechtnis.txt` (Stimmung, Bedürfnisse, Vorlieben),
`katze.log` (Protokoll des letzten Starts) und, nur mit KI, `ki.log`, `katze-ki.txt` und
`katze-schluessel.bin`.

## Mit KI (optional)

Alles im Menüpunkt **KI (optional)** ist aus, bis man es einschaltet. Jede Stufe hat ihren
eigenen Schalter und zeigt beim Einschalten, was sie sieht und wohin es geht. Für alle gilt:

- Keine Tastatureingaben, keine Fenstertitel, keine Fensterinhalte (außer dem Bildausschnitt
  der Stufe 2, der den Rechner nicht verlässt).
- Jede Anfrage und jede Antwort steht in `ki.log` („Protokoll ansehen“ im Menü), das Menü
  zeigt die Zahl der Anfragen der letzten Stunde.
- Harte Grenze: `ki_anfragen_pro_stunde` (Standard 12) je Stufe, Gespräche höchstens 60 pro
  Stunde. Im Vollbild, bei gesperrtem Bildschirm, wenn seit zehn Minuten niemand etwas
  getan hat, und während sie versteckt ist, wird nichts gefragt.
- Die KI bewegt sie nicht selbst. Sie verschiebt nur die Gewichte ihrer Tätigkeiten
  (zwischen halb und anderthalb so stark, das klingt in etwa 15 Minuten wieder ab) und färbt
  die Stimmung, die im Menü steht. Laufen, Springen und Physik bleiben, wie sie sind.

### Stufe 1: Stimmung, lokal

Braucht [Ollama](https://ollama.com) auf dem eigenen Rechner und ein Sprachmodell, zum
Beispiel `ollama pull llama3.2`. Etwa alle fünf Minuten bekommt das Modell: Wochentag und
Uhrzeit, wie lange du schon arbeitest oder Pause machst, den Namen des Programms im
Vordergrund (etwa `code.exe`, nie den Fenstertitel) und ihre Bedürfnisse und Stimmung. Es
antwortet mit einem Stimmungswort, Gewichten für ihre Tätigkeiten und ab und zu einem kurzen
Gedanken.

**Gedankenblasen** (abschaltbar) erscheinen nur in Pausen, also wenn du am Rechner bist,
aber seit einer Weile nicht tippst. Sobald du wieder tippst, verblasst die Blase.

### Stufe 2: Hinsehen, lokal

Braucht ein Bildmodell in Ollama, zum Beispiel `ollama pull moondream`. Ab und zu sieht es
einen kleinen, verkleinerten Ausschnitt des Bildschirms rund um die Katze (höchstens
256 × 256 Pixel). Ist dort etwas, das eine Katze reizt (ein Ball oder Vogel in einem Video),
schaut sie hin oder geht dorthin. Der Ausschnitt bleibt im Speicher, wird nie gespeichert und
nur an `127.0.0.1` geschickt. Solange das Modell hinsieht, trägt ihr Symbol einen blauen Punkt.

Beide lokalen Stufen sprechen nur mit diesem Rechner: `ki_lokal_adresse` muss `localhost`,
`127.0.0.1` oder `::1` sein, sonst bleiben sie still.

### Stufe 3: Mit ihr reden, Claude

Ein Gesprächsfenster („Mit … reden“ im Menü). Es braucht einen eigenen API-Schlüssel von
[console.anthropic.com](https://console.anthropic.com) (kostenpflichtig, abgerechnet nach
Nutzung). Den fügt man beim ersten Öffnen ins Fenster ein; er wird mit DPAPI verschlüsselt
gespeichert, sodass nur dein Windows-Benutzer ihn lesen kann.

Gesendet wird nur, was du im Fenster schreibst, dazu Uhrzeit, ihre Stimmung und Bedürfnisse
und ein paar Notizen, die sie sich aus früheren Gesprächen gemerkt hat (`katze-ki.txt`).
Nie Bildschirminhalte oder Fenstertitel. Sie antwortet kurz und wie eine Katze, als die
Persönlichkeit, die sie hat, kann sich zu dir aufmachen, ein Spiel anregen oder sich
hinlegen, und macht auch beleidigt keine Vorwürfe. Ein neuer Tag beginnt ein neues Gespräch;
was sie sich gemerkt hat, bleibt. „Erinnerungen löschen“ im Menü vergisst alles.

### Modelle

`ki_lokal_modell`, `ki_bild_modell` und `ki_cloud_modell` stehen auf `auto`:

- lokal nimmt sie das erste passende Modell, das Ollama installiert hat,
- für Gespräche fragt sie die Modellliste der API und nimmt das neueste Opus-Modell.

Wer ein bestimmtes oder günstigeres Modell möchte, trägt dessen Namen (Ollama) bzw. dessen
Modell-ID aus der Anthropic-Dokumentation statt `auto` ein. Lehnt die API einzelne Optionen
der Anfrage ab, versucht sie es ohne sie noch einmal.

## Entfernen

„Deinstallieren …“ der Windmühle beendet auch die Katze, löscht ihren Autostart-Eintrag und
mit dem Ordner `%APPDATA%\Windmill` alles, was sie gespeichert hat, einschließlich des
API-Schlüssels.
