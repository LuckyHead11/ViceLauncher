<p align="center"><img src="src/logo.png" alt="ViceLauncher" width="128"></p>

<h1 align="center">ViceLauncher</h1>

<p align="center">
  <strong>Ein schneller, stabiler Launcher für PC-Ports von GTA, in Rust geschrieben.</strong><br>
  Finde den Port, der zu deinem PC passt, installiere ihn mit einem Klick und spiele. Für Windows, macOS, Linux und das Steam Deck. Und tritt im selben Fenster Mehrspieler-Servern bei.
</p>

<p align="center">
  <a href="https://github.com/LuckyHead11/ViceLauncher/releases/latest"><img alt="Neueste Version" src="https://img.shields.io/github/v/release/LuckyHead11/ViceLauncher?style=for-the-badge&label=download&color=7B5CFF"></a>
  <a href="#in-rust-geschrieben"><img alt="In Rust geschrieben" src="https://img.shields.io/badge/made%20in-Rust-CE422B?style=for-the-badge&logo=rust&logoColor=white"></a>
  <a href="https://luckyhead11.github.io/ViceLauncher/"><img alt="Offene Launcher" src="https://img.shields.io/endpoint?style=for-the-badge&url=https%3A%2F%2Fvice.kirbybirdies.com%2Fapi%2Fbadge.json"></a>
  <a href="https://github.com/LuckyHead11/ViceLauncher/stargazers"><img alt="Sterne" src="https://img.shields.io/github/stars/LuckyHead11/ViceLauncher?style=for-the-badge&color=E0A93B"></a>
</p>

<p align="center">
  <a href="#installation">Installation</a> &middot;
  <a href="#online-spielen">Online</a> &middot;
  <a href="#in-rust-geschrieben">Rust</a> &middot;
  <a href="#funktionen">Funktionen</a> &middot;
  <a href="#eingebaute-ports">Ports</a> &middot;
  <a href="#das-vice-board">Vice Board</a> &middot;
  <a href="#sicherheit-und-datenschutz">Datenschutz</a> &middot;
  <a href="#problembehebung">Hilfe</a>
</p>

<p align="center"><a href="README.md">English</a> &middot; <strong>Deutsch</strong> &middot; <a href="README.es.md">Español</a> &middot; <a href="README.fr.md">Français</a> &middot; <a href="README.pt.md">Português</a> &middot; <a href="README.ru.md">Русский</a> &middot; <a href="README.zh-CN.md">简体中文</a></p>

<p align="center"><img src="screenshots/play.png" alt="Der Tab Spielen mit einem empfohlenen Port, deinen installierten Ports und dem Vice Board" width="900"></p>

> [!IMPORTANT]
> ViceLauncher enthält keine Spieldateien. Jeder Port nutzt die Kopie, die du schon besitzt. Sie wird mit dem Ordner des Ports verknüpft, nicht kopiert.

> [!NOTE]
> Auf Deutsch lässt sich der Launcher auf der ersten Seite der Einrichtung oder unter Einstellungen, Aussehen umstellen, ab Version 3.0.7. Bei Abweichungen gilt die [englische Fassung](README.md).

## Online spielen

**Mehrspieler ist eingebaut.** Der Tab **Online** zeigt alle Server von FasterMP, VI:MP, AmericasM und LeonidaMP in einer Liste, mit aktuellen Spielerzahlen von [PortWatch](https://portwatch-vi.xyz/servers/). Wähle einen und drücke **Beitreten**.

- **Er richtet sich selbst ein.** Der Launcher lädt die Mehrspieler-Mod von der Seite ihres Herstellers, setzt sie in deinen Port, trägt deinen Spielernamen ein und bringt dich auf den Server (Windows).
- **Du wählst den Port** für jede Mod. Angeboten werden nur Ports, in denen die Mod läuft.
- **Finde deinen Server.** Suche, filtere nach Mod, Art und Sprache und halte Favoriten oben.
- **Der Einzelspieler bleibt deiner.** FasterMP, VI:MP und LeonidaMP werden nach dem Online-Spiel wieder aus dem Port entfernt.

Die Mehrspieler-Mods stammen von anderen. Unter Linux und macOS kannst du die Liste ansehen und Name oder Adresse eines Servers kopieren.

## In Rust geschrieben

ViceLauncher 3 wurde von Grund auf neu in [Rust](https://www.rust-lang.org) geschrieben, für Tempo und Stabilität.

- **Schnell.** Es ist ein natives Programm, gezeichnet von deiner Grafikkarte. Es steckt kein Browser darin, und vorher muss nichts anderes installiert werden.
- **Stabil.** Rust schließt viele Arten von Speicherfehlern aus, bevor das Programm überhaupt gebaut ist. Downloads, Installationen und Prüfungen laufen im Hintergrund, das Fenster reagiert also weiter.
- **Überall gleich.** Windows, macOS, Linux und das Steam Deck bekommen ein Programm aus einem Code, mit denselben Seiten. Die Tests laufen auf allen drei Systemen.

## Auf einen Blick

| | |
| --- | --- |
| **Mehrspieler eingebaut** | Server von FasterMP, VI:MP, AmericasM und LeonidaMP in einer Liste. Beitreten installiert die Mod und bringt dich hin (Windows). |
| **In Rust geschrieben** | Ein schnelles, natives Programm für Windows, macOS, Linux und das Steam Deck. |
| **Ports für deinen PC bewertet** | Sieh, wie gut jeder zu Grafikkarte, Prozessor und Arbeitsspeicher passt. |
| **Grafik-Voreinstellungen** | Ein Regler von Ultra-FPS bis Ultra-Qualität, für jeden Port mit Bildoptionen. |
| **Seiten, wie du sie willst** | Ordne Spielen und die Seite jedes Ports mit echten Feldern an, die du ziehst und in der Größe änderst. |
| **Beste Einstellungen, für dich gefunden** | Kurze Testflüge durch die Stadt wählen die Grafik-Voreinstellung für deinen PC. |
| **Controller** | PlayStation 4 und 5, Xbox, Switch, Steam, 8BitDo und die meisten anderen, mit Umbelegung, Neigung und Maussteuerung. |
| **Mods** | Jeder Mod auf PortWatch, ohne die anderen Launcher, mit den Ergebnissen der Tester für deinen Port. |
| **Spielstände** | Sicherungen vor jedem Start, ein Spielstand für alle Ports und Story-Fortschritt. |
| **Sitzungsberichte** | Bildrate, Lows, Speicher und ein Diagramm für jedes Spielen. |
| **Virenprüfung** | Ports und Mods werden vor der Installation geprüft: mit Microsoft Defender unter Windows oder ClamAV unter Linux, falls vorhanden. |

## Funktionen

### Ports

<img src="screenshots/port.png" alt="Der Tab Ports mit der geöffneten Seite eines Ports" width="100%">

- **Eine Liste, die mit den Projekten geht.** Sie zeigt die ersten zehn von [PortWatch](https://portwatch-vi.xyz) und ein paar [mehr](#eingebaute-ports). Installierte Ports bleiben immer darin, und eine Karte in der Ecke meldet neue.
- **Für deinen PC bewertet.** Ein goldener Rahmen markiert den am weitesten fortgeschrittenen Port, der darauf läuft.
- **Was andere erreichen.** Die Seite eines Ports zeigt die übliche Bildrate von Spielern mit deiner Grafikkarte, sobald genug Werte da sind, und alle Bewertungen.
- **Ein Klick zum Installieren.** Das Spiel wird mit dem Ordner des Ports verknüpft, er belegt also nur Platz für eigene Dateien. Ausnahme ist larp-more-better: Er legt eine eigene Kopie an, rund 65 GB.
- **Mehrere nacheinander installieren,** und jeden davon anhalten oder überspringen.
- **Wähle eine Version.** Bleib bei der neuesten oder lege eine ältere fest.
- **Kopien entfernter Ports.** Ist ein Port nicht mehr auf GitHub, sucht der Launcher eine Kopie auf GTA HUB. Diese Kopien haben keine Prüfsumme. Abschalten kannst du das unter **Einstellungen, Updates**.
- **Fehler in klaren Worten.** Eine gescheiterte Installation oder ein Absturz bekommt eine eigene Seite mit Lösungsvorschlägen.
- **Eigene Ports.** Füge einen Port hinzu, der nicht auf der Liste steht.
- **Eine Prüfung deines PCs.** Sie zeigt, was einen Port stoppt oder bremst, und wie du es behebst.
- **Seiten, die du selbst einrichtest.** Über das Zahnrad auf Spielen und auf der Seite eines installierten Ports ziehst du die echten Felder, änderst ihre Größe und siehst eine Vorschau. Anordnungen lassen sich speichern, und jeder Port kann seine eigene haben.
- **Zurück nach einem schlechten Update.** Die Version davor bleibt erhalten. Ein Klick bringt sie zurück, und deine Spielstände bleiben.
- **Entfernte Ports.** Sie bleiben eine Woche in deiner Liste, oder für immer, wenn du willst. Eine Einstellung zeigt alle.

### Optionen

<img src="screenshots/options.png" alt="Die Optionen eines Ports mit dem Regler für die Grafik" width="100%">

- **Fünf Voreinstellungen:** Ultra-FPS, FPS, Ausgewogen, Qualität und Ultra-Qualität.
- **Vorschläge für deine Grafikkarte,** die du mit einem Klick übernimmst.
- **Jede Option in klaren Worten,** aus der Dokumentation des Ports, in durchsuchbaren Gruppen.
- **Meine besten Einstellungen finden.** Wähle deine Bildrate, und bis zu drei kurze Testflüge finden die beste Voreinstellung, die sie hält. Unter Windows, gemacht von [VIrage](https://github.com/VIrage-bench/VIrage).
- **Setup-Codes.** Schicke einem Freund deine Optionen und Mods für einen Port als kurzen Code. Er sieht jede Änderung vorher.

### Eingabe

<table>
  <tr>
    <td width="50%"><img src="screenshots/input.png" alt="Live-Ansicht eines Controllers"></td>
    <td width="50%"><img src="screenshots/tilt.png" alt="Neigungssteuerung mit einem 3D-Controller"></td>
  </tr>
  <tr>
    <td align="center"><sub>Die Live-Ansicht zeigt, was du drückst und was beim Spiel ankommt.</sub></td>
    <td align="center"><sub>Die Neigungssteuerung dreht sich mit dem Controller in deinen Händen.</sub></td>
  </tr>
</table>

- **PlayStation 4 und 5, Xbox, Switch 1 und 2, beide Steam Controller, 8BitDo und die meisten anderen.** Zwei Joy-Cons arbeiten als ein Controller.
- **Deine Belegung.** Ändere jede Taste, stimme Sticks und Trigger ab und behalte alles in Profilen.
- **Maus und Neigung.** Bewege die Maus mit einem Stick oder durch Neigen, und lenke oder schau durch Neigen. Xbox-Controller haben keinen Bewegungssensor, dort geht das nicht.
- **Zurück zum Launcher.** Halte HOME, Xbox oder PS 5 Sekunden, um vom Spiel zum Launcher zu wechseln, und noch einmal für zurück.
- **Der Launcher selbst** lässt sich mit einem Controller bedienen: A wählt aus, B geht zurück, LB und RB wechseln den Tab.

#### Tastatur und Maus

Du musst nichts hinzufügen: Ports haben einen eigenen Modus für Tastatur und Maus, in dem die Tasten wie ein Controller wirken. Zwei Erweiterungen geben dir stattdessen echte PC-Steuerung. **Nimm eine davon, nicht beide.**

| | TrueKeys | JF PC Native Controls |
| --- | --- | --- |
| **Wo es das gibt** | **Eingabe, Einrichtung** | **Mods** |
| **Installiert für** | Dein Spiel, also gilt es für alle Ports unten | Jeweils einen Port |
| **Läuft mit** | VODKA, Vodka Continued, Tequila, victory-bogdy, Suspect und PengVIn | VODKA, Larpcity, larp-more-better, victory-bogdy und Darner |
| **Tasten ändern** | Im eigenen Programm | F2 im Spiel |

- **Unsicher?** Beginne mit dem eigenen Modus des Ports. Willst du echte PC-Steuerung, nimm TrueKeys, wenn dein Port in seiner Spalte steht, und JF PC Native Controls für larp-more-better, Larpcity und Darner.
- **Beide hinzugefügt?** Solange JF PC Native Controls an ist, hält ViceLauncher TrueKeys aus diesem Port heraus.
- **Die Engine Native von Tequila** läuft nicht mit TrueKeys. Die normale schon.

### Mods

<img src="screenshots/mods.png" alt="Der Tab Mods" width="100%">

- **Jeder Mod auf PortWatch,** ohne die dort gelisteten anderen Launcher, mit den Ergebnissen der Tester für jeden Port. Der Launcher warnt, bevor er einen Mod hinzufügt, der für deinen nicht bestätigt ist. Einige lassen sich nicht automatisch installieren und nennen den Grund.
- **Installierte Mods.** Sieh sie je Port, schalte sie ein oder aus, aktualisiere oder entferne sie, und übernimm einen Mod von einem anderen Port mit einem Klick.
- **Sets.** Lege benannte Mod-Sets für einen Port an und wechsle zwischen ihnen.
- **Ohne Mods.** Starte einen Port einmal ohne seine Mods. Steckt ein Mod hinter einem Absturz, nennt ihn der Bericht.
- **Eigene Dateien.** Füge einen Mod aus einer Datei hinzu und entferne ihn später sauber.
- **Gehen diese Mods?** Sag nach dem Spielen, ob ein Mod funktioniert hat. Jeder Mod zeigt, was andere Spieler für jeden Port gesagt haben.
- **Nativ oder Klassisch.** Lege fest, für welche Version von Tequila, Suspect oder Vodka Continued ein Mod ist. Er wartet, während du die andere spielst.

### Spielstände

- **Eine Spielstandverwaltung für jeden Port.** Behalte Spielstände unter einem Namen und stelle sie wieder her, exportiere oder lösche sie.
- **Automatische Sicherungen** vor jedem Start und jedem Update.
- **Spielstandabgleich.** Nutze einen Spielstand in allen Ports. Der eigene jedes Ports wird vorher gesichert.
- **Story-Fortschritt,** aus dem Spielstand selbst gelesen.

### Statistik

<table>
  <tr>
    <td width="50%"><img src="screenshots/session.png" alt="Der Bericht einer Sitzung"></td>
    <td width="50%"><img src="screenshots/stats.png" alt="Die Seite Statistik"></td>
  </tr>
  <tr>
    <td align="center"><sub>Eine Sitzung, mit ihrer Bildrate von Anfang bis Ende.</sub></td>
    <td align="center"><sub>Alle Sitzungen zusammen, für jeden Port.</sub></td>
  </tr>
</table>

- **Ein Bericht je Sitzung:** Durchschnitt, Median, 1%- und 5%-Low, ein Bildraten-Diagramm, CPU, Arbeits- und Videospeicher sowie Bildschirmfotos. Die letzten 20 je Port bleiben.
- **Der Anfang zählt nicht,** 10 Minuten, wenn du es nicht änderst, damit Laden und Shader-Aufbau dem Port nicht schaden.
- **Eine Live-Konsole** zeigt Ausgabe, Bildrate und Speicher des Ports, während er läuft.
- **Teilen entscheidest du.** Ein Bericht verlässt deinen PC erst, wenn du auf **Teilen** drückst, mit bis zu fünf angekreuzten Bildschirmfotos.
- **Bildrate für jeden Port,** auch für die, die keine zeigen, mit echten und erzeugten Bildern als zwei Linien in einem Diagramm. Unter Windows und Linux.

### Dein Aussehen

<table>
  <tr>
    <td width="50%"><img src="screenshots/themes.png" alt="Fünf Designs in einem Bild: Light, Nord, Gruvbox Dark, Dracula und Tokyo Night"></td>
    <td width="50%"><img src="screenshots/setup.png" alt="Die erste Seite der Einrichtung"></td>
  </tr>
  <tr>
    <td align="center"><sub>Light, Nord, Gruvbox Dark, Dracula und Tokyo Night, fünf von 14 Möglichkeiten.</sub></td>
    <td align="center"><sub>Eine kurze Einrichtung für den Anfang.</sub></td>
  </tr>
</table>

- **14 Designs,** weniger Bewegung, hoher Kontrast, fetter Text und Statusfarben, die bei Farbenblindheit lesbar sind.
- **Steam.** Füge den Launcher oder jeden installierten Port zu Steam hinzu.
- **Caches.** Sieh, wie viel Platz Shader und Downloads jedes Ports brauchen, und leere sie.
- **KI-Werkzeuge.** Claude Code und OpenCode können den Launcher über einen lokalen MCP-Server steuern. Er ist aus, bis du ihn unter **Einstellungen, Erweitert** einschaltest, und antwortet nur auf diesem PC.

## Eingebaute Ports

Diese kann ViceLauncher installieren, starten und einrichten. Die Liste im Launcher zeigt die ersten zehn von PortWatch, dazu Coroq, VODKA, Vodka Continued und jeden installierten Port, sie ändert sich also. Aktuelle Werte und Bewertungen stehen auf dem [Vice Board](https://luckyhead11.github.io/ViceLauncher/).

| Port | Grafikkarten | Linux | Was es ist |
| --- | --- | --- | --- |
| AMER | NVIDIA, AMD | Proton | Ein Ableger von LarpCity für Karten mit 6 oder 8 GB, mit eigenen Builds für Karten ohne Raytracing. |
| CNF 2.0 | NVIDIA, AMD | Proton | Eine neue D3D12-Neuimplementierung des Larpcity-Ports mit FSR 4, DLSS, Bilderzeugung und einer reinen Controller-Oberfl?che. |
| Coroq | NVIDIA, AMD, Intel | Proton | Ein Port, der aus Kelvaroq entstand. ViceLauncher startet seine Engine direkt. |
| Darner | NVIDIA | Proton | Der NVIDIA-Build von VIctory als eigenes Programm, mit Einstellungen auf F1 und Werten auf F3. |
| Larpcity AMD | AMD | Nein | Larpcity mit den AMD-Korrekturen, FSR-Bilderzeugung und Anti-Lag 2. |
| larp-more-better | NVIDIA, AMD | Proton | DLSS, FSR und XeSS, Bilderzeugung, Hardwareprofile und ein Menü auf F10. |
| PengVIn | AMD | Nativ | Ein Port nur für Linux und Radeon-Karten mit RDNA 2, 3 und 4, aus dem Quellcode gebaut. |
| WingVIn | AMD | Nein | Die Windows-Version von PengVIn für Radeon RX 6000, 7000 und 9000 mit Resizable BAR. |
| SHADDER | NVIDIA, AMD, Intel | Proton | Für Karten ab 6 GB, mit DLSS, XeSS, FSR und Bilderzeugung. |
| Suspect | NVIDIA | Proton | Ein Port aus der VIctory-Linie mit allen Upscalern im Download, Bildratenanzeige auf F9 und Einstellungen auf F10. |
| Tequila | NVIDIA | Proton | Ein Port aus der VODKA-Linie mit eigenem Launcher und ausgewogener Shader-Vorbereitung. |
| Vice-Tay | NVIDIA | Proton | Ein Ableger von VIctory, abgestimmt auf einer RTX 4090. |
| VIctory lowmem | NVIDIA | Proton | Für eine Karte mit 6 GB und 16 GB Arbeitsspeicher gemacht. |
| VIctory xmem | AMD | Nativ | Ein Port nur für Linux, der den Speicher des Spiels direkt der Grafikkarte zuordnet. |
| VODKA | NVIDIA, AMD | Proton | Ein Ableger von Larpcity. **Wird nicht mehr gepflegt**; 0.9.2 ist die letzte Version. |
| Vodka Continued | NVIDIA, AMD | Proton | Führt VODKA fort, vor allem mit Korrekturen bei Speicher und Rucklern. |

## Installation

Lade die neueste Version von [Releases](https://github.com/LuckyHead11/ViceLauncher/releases/latest) herunter. Mehr braucht der Launcher nicht. Werkzeuge, die ein Port braucht, werden mit ihm installiert.

### Windows

Braucht Windows 10 22H2 mit 64 Bit oder Windows 11.

1. Starte **ViceLauncher-Setup-\<version\>.exe**. Es installiert nur für dich und fragt daher nicht nach einem Administrator.
2. Erscheint SmartScreen, wähle **Weitere Informationen**, dann **Trotzdem ausführen**. Das Installationsprogramm ist nicht signiert.

Ohne Installation? Entpacke **ViceLauncher-\<version\>-portable-win-x64.zip** irgendwohin und starte `ViceLauncher.exe`. Lass die Dateien und Ordner daneben liegen. Einstellungen landen weiter in deinem Benutzerordner; lege eine leere Datei namens `portable.txt` neben das Programm, damit sie auch dort bleiben.

### macOS

Du brauchst einen Mac mit Apple-Chip (M1 oder neuer) und macOS 15 oder neuer.

1. Entpacke **ViceLauncher-\<version\>-macos-arm64.zip**, verschiebe **ViceLauncher** in den Ordner **Programme** und öffne es.
2. macOS meldet, dass es die App nicht prüfen kann, weil sie nicht mit einem Apple-Entwicklerkonto signiert ist. Schließe die Meldung, öffne **Systemeinstellungen, Datenschutz & Sicherheit** und drücke **Dennoch öffnen**.

Diese Ports laufen auf einem Mac:

| Port | Braucht |
| --- | --- |
| WinMac | Jeden Apple-Chip, Rosetta und Apples Game Porting Toolkit |
| BareMetalVI | Jeden Apple-Chip, sonst muss nichts installiert werden |
| larp-macos | M3 oder neuer, macOS 27, 24 GB Arbeitsspeicher und CrossOver Preview |

Gemessene Bildraten und **Meine besten Einstellungen finden** gibt es auf dem Mac noch nicht.

### Linux

Braucht ein 64-Bit-System wie Ubuntu 24.04, Debian 13, Fedora 40 oder neuer und einen Grafiktreiber mit Vulkan. Windows-Ports brauchen außerdem Steam mit einer Proton-Version.

**AppImage**, das sich selbst aktualisieren kann:

```sh
chmod +x ViceLauncher-<version>-linux-x86_64.AppImage
./ViceLauncher-<version>-linux-x86_64.AppImage
```

<details>
<summary><strong>Debian, Ubuntu, Mint, Fedora oder ohne root</strong></summary>

**Debian, Ubuntu, Mint:**

```sh
sudo apt install ./ViceLauncher-<version>-linux-x86_64.deb
```

**Fedora:**

```sh
sudo dnf install ./ViceLauncher-<version>-linux-x86_64.rpm
```

**Tarball oder zip**, nur für deinen Benutzer und ohne root:

```sh
tar -xzf ViceLauncher-<version>-linux-x86_64.tar.gz
cd ViceLauncher-<version>-linux-x86_64
./install-linux.sh
```

</details>

Controller brauchen vielleicht einmal eine Berechtigung. Die Seite **Einrichtung** im Tab **Eingabe** erledigt das und fragt nach deinem Passwort.

### Steam Deck

Nutze das AppImage im Desktop-Modus und drücke unter **Einstellungen, Allgemein** auf **ViceLauncher zu Steam hinzufügen**. Aus dem Spielmodus öffnet sich der Launcher im Vollbild mit größerem Text und größeren Tasten. Auch jeder installierte Port lässt sich zu Steam hinzufügen. Lass bei diesen Einträgen die Steam-Option aus, die ein bestimmtes Kompatibilitätswerkzeug von Steam Play erzwingt, denn der Launcher startet Proton selbst.

### Erster Start

Eine kurze Einrichtung fragt nach zwei Ordnern und ein paar Vorlieben:

1. **Dein Spielordner**, der mit `game_scarlett_master.exe` darin.
2. **Ein Ordner für Ports** auf demselben Laufwerk. Das Spiel lässt sich nicht mit einem anderen Laufwerk verknüpfen.

Wähle dann einen Port, drücke **Installieren** und danach **Spielen**. Der erste Start eines Ports kann dauern, weil er seine Shader aufbaut.

## Aktualisieren

- **Ports** zeigen eine Taste zum Aktualisieren mit den Versionshinweisen. **Einstellungen, Updates** kann regelmäßig prüfen und sie für dich aktualisieren.
- **Der unter Windows installierte Launcher, das portable Zip, die Mac-App, das AppImage und das Tarball** aktualisieren sich selbst und starten danach die neue Version. Ein großes Update zeigt die Änderungen auf einer ganzen Seite, eine Fehlerbehebung in einem kleinen Fenster.
- **Die Pakete `.deb` und `.rpm`** tun das nicht. Lade das neue Paket und installiere es genauso.

Du kommst von 2.6 oder älter? Einstellungen, Ports und Spielstände werden aus denselben Ordnern gelesen wie zuvor.

## Das Vice Board

[Die öffentliche Seite](https://luckyhead11.github.io/ViceLauncher/) geht ganz ohne Installation. Sie zeigt, wer spielt, wie weit jeder Port ist, Bewertungen, Hardware und die Sitzungsberichte, die Leute geteilt haben. Jeder Port hat eine eigene Seite.

Zahlen und Bewertungen zu teilen ist freiwillig. [Was genau gesendet wird](https://luckyhead11.github.io/ViceLauncher/privacy.html) nennt jedes Feld. Deine Antwort kannst du unter **Einstellungen, Allgemein** ändern.

## Sicherheit und Datenschutz

- **Eine Meldung zählt den Launcher.** Beim ersten Start sendet er eine Zufallszahl, seine Version und ob er unter Windows, macOS oder Linux läuft an das Vice Board, noch bevor du etwas zum Teilen wählst.
- **Alles andere entscheidest du.** Mit eingeschaltetem Teilen sendet er auch deine Hardware, den gespielten Port, wie er lief und welche gelisteten Mods an waren. Name, Konto, Spielordner, Spielstände und Protokolle werden nie gesendet.
- **Dein Spielordner wird vom Launcher nur gelesen.** Ports bekommen Verknüpfungen dorthin. Ändert ein Port darüber eine Spieldatei, kann der Launcher das nicht verhindern, prüft es aber beim Schließen und sagt es dir.
- **Weitere Verbindungen** gehen zu PortWatch, GitHub und den anderen Seiten, die Ports anbieten, sowie zu Werkzeugen, die ein Port zum Bauen braucht.
- **Absturzberichte** öffnen sich in deinem Browser, du kannst sie also vor dem Senden lesen und ändern.
- **Jeder Port und Mod wird auf Viren geprüft,** bevor er entpackt wird, mit Microsoft Defender unter Windows und ClamAV unter Linux, falls vorhanden. Ein Port aus Quellcode wird vor dem Bauen geprüft. Die Seite des Ports zeigt das Ergebnis, und unter **Einstellungen, Updates** lässt es sich abschalten.
- **Der Tab Online** liest die Serverliste von PortWatch. Beim Beitreten wird die Mehrspieler-Mod von der Seite ihres Herstellers geladen und mit dessen Prüfsumme verglichen; AmericasM veröffentlicht keine.

## Problembehebung

- **Die Tastatur tut in einem Port nichts.** Hast du beide Erweiterungen hinzugefügt, entferne eine, siehe [Tastatur und Maus](#tastatur-und-maus).
- **Beim Drücken von Spielen passiert nichts.** Prüfe den Spielordner unter **Einstellungen, Allgemein** und öffne dann das neueste Protokoll über die **Werkzeuge** des Ports.
- **Die Spielstandverwaltung zeigt den falschen Ordner.** Nutze dort **Ordner ändern**.
- **Eine Sitzung hat keine Bildrate.** Der Port gibt keine aus, und der Launcher konnte sie nicht messen. Der Bericht behält alles andere.
- **Eine Sitzung hat unter Linux keine Bildschirmfotos.** Installiere `grim`, `spectacle`, `scrot` oder ImageMagick.
- **Der Launcher findet Proton nicht.** Installiere Steam und eine Proton-Version, dann starte den Launcher neu.
- **Etwas anderes?** [Eröffne ein Issue](https://github.com/LuckyHead11/ViceLauncher/issues) und hänge das Protokoll an.

## Für Fortgeschrittene

<details>
<summary><strong>Wo alles liegt</strong></summary>

| Was | Windows | Linux |
| --- | --- | --- |
| Einstellungen und Protokolle | `%LOCALAPPDATA%\ViceLauncher` | `~/.local/share/ViceLauncher` |
| Benannte Spielstände und Sicherungen | `saves` in diesem Ordner | ebenso |
| Sitzungsberichte | `sessions` in diesem Ordner | ebenso |
| Ports | der Ordner, den du gewählt hast | ebenso |

Auf einem Mac liegen Einstellungen und Protokolle in `~/Library/Application Support/ViceLauncher`, der Rest ist gleich.

Beim Deinstallieren des Launchers bleiben diese Ordner bestehen. Lösche sie selbst, um alles zu entfernen.

</details>

<details>
<summary><strong>Befehlszeile</strong></summary>

Das installierte Programm läuft auch ohne Fenster:

```sh
vicelauncher --list            # Ports und was installiert ist
vicelauncher --install <id>    # einen Port installieren
vicelauncher --update <id>     # einen installierten Port aktualisieren
vicelauncher --run <id>        # einen Port starten und warten, bis er schließt
vicelauncher --shortcut <id>   # eine Verknüpfung auf den Desktop legen
vicelauncher --help            # alles andere
```

</details>

<details>
<summary><strong>Aus dem Quellcode bauen</strong></summary>

Der ganze Launcher liegt in `rust/`. Du brauchst Rust 1.100.1; `rust/rust-toolchain.toml` wählt es für dich.

```sh
cd rust
cargo run -p vicelauncher                 # bauen und starten
cargo test --workspace                    # Tests
cargo run -p vicelauncher -- --selftest   # Selbsttest
```

Installiere unter Ubuntu zuerst das hier:

```sh
sudo apt install build-essential pkg-config libfontconfig-dev libwayland-dev \
  libxkbcommon-dev libxcb1-dev libxkbcommon-x11-dev libvulkan1 libdbus-1-dev
```

Für die Linux-Pakete führe `cargo build --release --locked -p vicelauncher` in `rust` aus, dann `./scripts/build-linux.sh --fetch-appimagetool` im Hauptordner. Sie landen in `dist/`.

Die alten Launcher in C# und Python liegen noch in `src/` und `linux/`, bekommen aber keine Updates mehr.

</details>

## Übersetzungen

Diese Seite, der Launcher und das Vice Board lassen sich übersetzen. [So hilfst du mit](Languages/README.md).

## Verlauf der Sterne

<a href="https://www.star-history.com/?repos=luckyhead11%2Fvicelauncher&type=date&legend=top-left">
 <picture>
   <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/chart?repos=luckyhead11/vicelauncher&type=date&theme=dark&legend=top-left" />
   <source media="(prefers-color-scheme: light)" srcset="https://api.star-history.com/chart?repos=luckyhead11/vicelauncher&type=date&theme=light&legend=top-left" />
   <img alt="Diagramm zum Verlauf der Sterne" src="https://api.star-history.com/chart?repos=luckyhead11/vicelauncher&type=date&legend=top-left" />
 </picture>
</a>

<p align="center">Wenn dir ViceLauncher gute Dienste leistet, hilft <a href="https://github.com/LuckyHead11/ViceLauncher/stargazers">ein Stern</a> anderen, ihn zu finden.</p>

portwatch-verify-emtqhh5xow8j
