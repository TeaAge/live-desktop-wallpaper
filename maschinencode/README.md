# Windmühle in reinem Maschinencode

Eine Terminal-Simulation des **Windmühlen-Problems** (IMO 2011, Aufgabe 2), direkt in
x86-64-Maschinencode geschrieben. Es gibt **keinen Assembler, keinen Compiler und keinen
Linker**: Jedes Byte der ausführbaren ELF-Datei wurde von Hand kodiert, einschließlich
ELF-Header, Opcodes, Adressen und Sprungabständen.

![Screenshot](windmuehle.png)

## Das Problem

Sei 𝒮 eine endliche Menge von mindestens zwei Punkten in der Ebene, von denen keine drei
auf einer Geraden liegen. Eine Gerade ℓ geht durch genau einen Punkt P ∈ 𝒮 und dreht
sich im Uhrzeigersinn um P, bis sie einen anderen Punkt Q ∈ 𝒮 trifft. Dann wird Q zum
neuen Drehpunkt, und so weiter.
**Zu zeigen:** P und ℓ lassen sich so wählen, dass jeder Punkt unendlich oft Drehpunkt wird.

Kern des Beweises: Die Anzahl der Punkte auf jeder Seite der Linie bleibt unverändert.
Startet man ausgewogen (hier 4 : 4), so geht die Linie bei jeder halben Umdrehung durch
jeden Punkt.

## Was die Simulation zeigt

- **rot**: aktueller Drehpunkt
- **gelb**: ein Punkt, den die Linie gerade trifft
- **cyan / grün**: die beiden Seiten der Linie. Die Statuszeile zählt sie, und die
  Zählung bleibt immer 4 : 4.
- **Besuche**: wie oft jeder Punkt bisher Drehpunkt war

## Ausführen

Benötigt Linux auf x86-64:

```sh
chmod +x windmuehle
./windmuehle
```

Das Programm läuft 50 Drehpunktwechsel lang (etwa 16 s) und beendet sich dann.

## Aus dem Hex-Quelltext neu bauen

`windmuehle.hex` ist der eigentliche Quelltext: Hexbytes, alles nach `#` ist Kommentar.
Jeder Befehl steht mit seinem Offset da. Zum Umwandeln werden nur die Hexziffern zu Bytes
gemacht, es wird nichts übersetzt:

```sh
python3 -c "import sys;t=open('windmuehle.hex').read();open('windmuehle','wb').write(bytes.fromhex(''.join(l.split('#')[0] for l in t.splitlines())))"
```

## Aufbau (1598 Bytes)

| Offset  | Inhalt |
|---------|--------|
| `0x000` | ELF-Header (64 B) und Program-Header (56 B), ein RWX-Segment ab `0x400000` |
| `0x078` | Koordinaten der 9 Punkte, `timespec` für `nanosleep` (40 ms) |
| `0x0D0` | Texte (UTF-8 und ANSI-Farbcodes) |
| `0x1C8` | Code: Hauptschleife, Zahlenausgabe, Rahmen, Bildaufbau |

Alles rechnet mit ganzen Zahlen, ohne Gleitkomma und ohne Winkelfunktionen:

- **Nächster Drehpunkt:** Das Vorzeichen des Kreuzprodukts `D × (Q−P)` bestimmt die
  Seite. Mit `B × w < 0` erkennt das Programm, welchen Punkt die Linie zuerst erreicht.
- **Animation:** Die Zwischenrichtungen sind `(8−k)·D + k·B`. Weil der Drehwinkel unter
  180° liegt, dreht sich diese Richtung gleichmäßig in eine Richtung.
- **Linie zeichnen:** Eine Zelle gehört zur Linie, wenn `4·(F × (c−P))² < |F|²` gilt,
  also wenn ihr Abstand kleiner als 0,5 ist.

## Anpassen

- **Anzahl der Schritte:** das Byte `32` in der Zeile `@44` (`REMAIN = 50`)
- **Geschwindigkeit:** `tv_nsec` im timespec bei `0x0C0`
- **Punkte:** die Arrays bei `0x078` (X) und `0x09C` (Y). Keine drei Punkte dürfen auf
  einer Geraden liegen, und der Startpunkt (Index 5) braucht eine waagrechte Linie mit
  4 Punkten darüber und 4 darunter.

Außerdem liegt `programm.hex` bei: ein kleines „Hallo Welt“ mit einer Ziffern-Schleife
(241 Bytes), ebenfalls von Hand kodiert.
