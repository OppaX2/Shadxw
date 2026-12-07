# Shadxw 0.5.6 — Forge, NeoForge und Mod-Kompatibilität

Shadxw ist ein eigenständiger Minecraft-Java-Launcher für Windows 11 x64. Die Desktop-Oberfläche basiert auf Tauri 2, Vite und Rust. Ziel dieser Version ist der direkte Java-Start aus Shadxw heraus, ohne den offiziellen Minecraft Launcher zu öffnen.

## In dieser Version

- Monochromes, schwarzes Launcher-UI mit dezenten Scan-/Shard-Animationen.
- Profilverwaltung mit eigener Instanzstruktur und unabhängigen Spielordnern.
- Direkter Start mit Vanilla, Fabric, Quilt, Forge und NeoForge; alte Forge-Profile vor 1.13 werden über eingebettete Legacy-Metadaten vorbereitet.
- Modrinth-basierter Mod-Kompatibilitäts-Resolver für Minecraft-Versionen und Loader: SHA-1-Erkennung, Ziel-Release-Suche, erforderliche Abhängigkeiten und transaktionales Backup der Ziel-Mods.
- Mojang-Versionsmanifest mit Release-, Snapshot-, Old-Beta- und Old-Alpha-Einträgen.
- Minecraft-Installer für Client-JAR, Bibliotheken, Assets, Legacy-Asset-Aliases und SHA-1-Prüfung.
- Automatische Java-JRE-Ermittlung anhand der Versionsmetadaten und Download einer passenden Windows-x64-JRE von Eclipse Adoptium.
- ZIP-Entpacken mit Pfadschutz und SHA-256-Prüfung der Runtime, soweit vom Anbieter bereitgestellt.
- Windows-Native-Libraries extrahieren und JVM-/Game-Argumente aus Mojangs Versionsmetadaten zusammensetzen.
- Direkter Start des Java-Prozesses (`javaw.exe`) mit separatem Spielordner pro Shadxw-Profil.
- Microsoft Device Code Flow für private Microsoft-Konten über `/consumers`.
- Xbox Live → XSTS → Minecraft Services Authentifizierung und Prüfung der Java-Edition-Berechtigung.
- Refresh-Token wird im Windows Credential Manager gespeichert. Keine Kennwörter oder Tokens werden in der UI oder in Shadxw-Logs geschrieben.

## Wichtige Voraussetzung: eigene Microsoft-App-ID

Für einen echten direkten Spielstart wird ein Microsoft-Konto benötigt, das Minecraft Java Edition besitzt. Shadxw öffnet den offiziellen Minecraft Launcher nicht, benötigt aber trotzdem eine gültige Microsoft-/Xbox-/Minecraft-Sitzung.

Die Anmeldung ist als Public-Client-Device-Code-Flow implementiert. Dafür muss eine legitime Microsoft-App-Registrierung existieren, die persönliche Microsoft-Konten unterstützt und Public Client Flows / Device Code Flow zulässt. Die öffentliche Application (Client) ID wird in **Einstellungen → Microsoft-Konto** eingetragen.

**Zusätzliche Minecraft-Freigabe:** Eine normale Microsoft-Entra-App-Registrierung garantiert noch keinen Zugriff auf Minecraft Services. Der Endpunkt `login_with_xbox` kann eine neue Client-ID mit HTTP 403 `Invalid app registration` ablehnen. In diesem Fall muss die Client-ID zusätzlich von Minecraft Services für Drittanbieter-Launcher akzeptiert/freigegeben werden; das lässt sich nicht durch weitere Entra-Berechtigungen oder eine andere Redirect-URI reparieren. Microsoft-Q&A-Fälle aus 2026 berichten genau diese serverseitige Ablehnung, und unabhängige Launcher-Dokumentation bestätigt, dass die Freigabe vor echtem Minecraft-Login erforderlich sein kann. Eine Freigabe ist nicht garantiert. Shadxw zeigt dafür jetzt eine konkrete Fehlermeldung. [Microsoft Q&A: Invalid app registration](https://learn.microsoft.com/en-us/answers/questions/5984225/minecraft-services-http-403-invalid-app-registrati) · [Xol: Sign-in and accounts](https://docs.xol.dev/topics/sign-in/).

- Es wird **kein Client Secret** abgefragt oder eingebettet.
- Die Client-ID ist eine öffentliche Kennung, kein Passwort.
- Das Refresh-Token wird über Windows Credential Manager geschützt gespeichert.
- Kurzlebige Microsoft-/Minecraft-Zugriffstokens werden nur zur Authentifizierung und für den Java-Start verwendet und nicht in Dateien oder Logs abgelegt.
- Die Minecraft-Startargumente enthalten den Minecraft-Zugriffstoken entsprechend dem offiziellen Client-Startprotokoll. Lokale Prozesse desselben Windows-Benutzers können grundsätzlich Prozessargumente untersuchen; verwende daher nur vertrauenswürdige Software auf deinem PC.
- Shadxw akzeptiert keine fremden Launcher-Cookies oder kopierten Sitzungstokens und umgeht keine Besitz-, Alters- oder Familienbeschränkungen.

### Anmeldung

1. Eigene Microsoft Application (Client) ID in Shadxw unter **Einstellungen → Microsoft-Konto** eintragen.
2. Auf der Startseite **Verbinden** wählen.
3. Shadxw öffnet die Microsoft-Geräteanmeldung. Den einmaligen Code dort selbst eingeben und das eigene Konto bestätigen.
4. Shadxw führt Xbox Live-, XSTS- und Minecraft-Authentifizierung durch und prüft das Java-Entitlement.
5. Nach erfolgreicher Anmeldung wird die Sitzung erneuert, wenn du später auf **Spielen** drückst.

Wenn Xbox/Microsoft eine Family- oder Kinderkonto-Beschränkung meldet, muss ein Erziehungsberechtigter die Kontoeinstellungen prüfen. Shadxw umgeht diese Einschränkungen nicht.

## Direkter Spielstart

1. Ein Vanilla-Profil auswählen.
2. Gewünschte Minecraft-Version wählen.
3. Falls sie noch nicht installiert ist, **Installieren & Spielen** auslösen oder zuerst im Versionsmanager installieren.
4. Einmalig mit einem berechtigten Microsoft-Konto verbinden.
5. Danach startet **Spielen** Minecraft direkt über `javaw.exe`; der offizielle Minecraft Launcher wird nicht geöffnet.

Beim Start prüft Shadxw die Sitzung erneut, lädt bei Bedarf die zugehörige Java-Runtime, extrahiert Windows-Natives und baut Classpath sowie Startargumente anhand der Versionsmetadaten. Die Minecraft-Startausgabe wird unter `game/instances/<profile-id>/logs/shadxw-launch.log` geschrieben. Zugriffstokens werden nicht in diese Logs geschrieben.

## Derzeitige Grenzen

- Windows x64 ist das Zielsystem.
- Modloader-Installer sind nur verfügbar, wenn der jeweilige Loader für den gewählten Minecraft-Patchstand eine passende Release-Version veröffentlicht hat. NeoForge existiert beispielsweise nicht für jede alte Forge-Version.
- Der Mod-Kompatibilitäts-Resolver konvertiert keine JAR-Bytecodes. Er identifiziert Modrinth-Dateien über SHA-1 und installiert eine echte Zielversion für die exakte Minecraft-Version und den exakten Loader.
- Nicht über Modrinth erkannte Dateien (z. B. private Mods und manche CurseForge-Dateien) werden als manuell zu prüfen gemeldet und verbleiben im Quellprofil.
- Beim Konvertieren bleibt das Quellprofil unverändert; vorhandene Mods im Zielprofil werden vor dem Austausch in .shadxw/mod-backups/ gesichert.
- CurseForge-Katalogsuche, Discord Rich Presence, Spotify und Ingame-HUD-Module sind nicht Teil dieses Launcher-Patches.
- Motion-Blur-Optionen werden im Launcher gespeichert; der tatsächliche Ingame-Renderer gehört zur späteren Client-Mod.
- Die Java-Runtime wird beim ersten Start einer Java-Hauptversion heruntergeladen; dafür wird zusätzlicher Speicherplatz benötigt.
- Ohne eine gültige eigene App-ID kann die Microsoft-Anmeldung nicht gestartet werden. Selbst mit einer gültigen Entra-App-ID kann Minecraft Services den Zugriff bis zur zusätzlichen Freigabe ablehnen. Shadxw enthält absichtlich keine fremde oder nicht autorisierte Client-ID und bietet keinen Offline-/Auth-Bypass.

## Starten unter Windows 11

`Start-Shadxw.ps1` zeigt Fehler jetzt an, hält das Konsolenfenster bis zur ENTER-Taste offen und schreibt zusätzlich ein Protokoll nach `logs/startup-YYYYMMDD-HHMMSS.log`. Alternativ kann `Start-Shadxw-Debug.cmd` per Doppelklick gestartet werden; dieses Fenster bleibt zusätzlich offen. Wenn der Start fehlschlägt, bitte die vollständige Fehlermeldung oder diese Logdatei teilen.


Voraussetzungen:

- Node.js (LTS empfohlen)
- Rust stable mit `x86_64-pc-windows-msvc`
- Visual Studio C++ Build Tools
- WebView2 Runtime

Im Projektordner PowerShell öffnen:

```powershell
Set-ExecutionPolicy -Scope Process Bypass
.\Start-Shadxw.ps1
```

Für einen Windows-Installer:

```powershell
.\Build-Shadxw.ps1
```

## Speicherorte

- Shadxw-Konfiguration: Tauri-App-Config-Verzeichnis (`state.json`).
- Minecraft-Dateien, Libraries, Assets, Versionen und Java: Tauri-App-Data-Verzeichnis unter `game/`.
- Profilordner: `game/instances/<profile-id>/`.
- Logs: `game/instances/<profile-id>/logs/shadxw-launch.log`.
- Microsoft-Refresh-Token: Windows Credential Manager, Service `dev.shadxw.launcher`.

## Änderungen in 0.5.3

- Cargo-Abhängigkeit korrigiert: reqwest 0.12.28 hat keine Cargo-Feature-Option `form`; die `.form()`-RequestBuilder-Methode ist in dieser Version ohne dieses Feature verfügbar. `form` wurde aus der Feature-Liste entfernt, `json` und `rustls-tls` bleiben aktiv.
- Projektversion in Cargo, Tauri und npm auf 0.5.3 vereinheitlicht.

## Änderungen in 0.5.2

- Startskript mit `try/catch/finally`, sichtbarer Fehlermeldung und Pause vor dem Schließen.
- Zusätzlicher Doppelklick-Starter `Start-Shadxw-Debug.cmd`, der das Konsolenfenster offen hält.
- Startprotokoll unter `logs/` zur Diagnose schneller Abstürze.
- Versionsnummern von npm, Tauri und Cargo auf 0.5.2 angehoben.
- Es wurde keine Minecraft-Authentifizierung geändert; die Version dient ausschließlich dazu, den eigentlichen Fehler sichtbar zu machen.

## Teststatus dieser Lieferung

In dieser Arbeitsumgebung wurden JavaScript-Syntax (`node --check`), JSON-Konfigurationen und die Projektstruktur geprüft. Der vollständige Tauri-/Rust-Build wurde **nicht** ausgeführt, weil hier weder Cargo noch rustc verfügbar sind. Außerdem lief `npm install` in dieser Umgebung in ein Timeout. Deshalb ist die Windows-Kompilierung auf deinem Rechner noch zu testen; es wird nicht behauptet, dass bereits eine fertige `.exe` vorliegt.

## Lizenzhinweise

Minecraft-Dateien werden zur Laufzeit von offiziellen Mojang-Downloadservern bezogen. Java wird bei Bedarf von Eclipse Adoptium heruntergeladen. Shadxw enthält keine Minecraft-Spielinhalte im Projektarchiv.


## v0.5.4 – Loader-Startprofile und Icon-Rebuild

- Fabric und Quilt werden über die offiziellen Meta-APIs erkannt und für die gewählte Minecraft-Version vorbereitet.
- Die jeweiligen Loader-Bibliotheken werden in den gemeinsamen `libraries`-Cache geladen und anhand der Download-Metadaten geprüft, soweit diese Checksummen liefern.
- Die Loader-Startmetadaten werden profilbezogen unter `instances/<profile-id>/.shadxw/loaders/` abgelegt.
- Beim Start werden Vanilla- und Loader-Bibliotheken sowie JVM-/Game-Argumente zusammengeführt. Der direkte Java-Start verwendet die Loader-`mainClass`.
- Forge und NeoForge bleiben sichtbar als noch nicht integrierte Installer-Prozessor-Workflows; es wird kein Vanilla-Start vorgetäuscht.
- Das Windows-App-Icon wurde aktualisiert. `Refresh-Shadxw-Icon-and-Loaders.ps1` führt `cargo clean -p shadxw` aus und startet danach den Launcher neu. Das entfernt nur Build-Artefakte des Shadxw-Crates; `node_modules` und Cargo-Abhängigkeiten bleiben erhalten.

Aktuell wirklich direkt unterstützt: Vanilla, Fabric und Quilt. Für Minecraft-Modloader ist eine gültige Minecraft-Kontositzung weiterhin erforderlich.


## v0.5.5 Auth-Flow-Korrektur

- Verwendet exakt `verification_uri`, die Microsoft im Device-Code-Response zurückgibt, statt eine URL fest zu codieren.
- Validiert die Verifizierungsadresse auf HTTPS und Microsoft-Domains.
- Verhindert parallele Loginversuche sowie zu frühe/doppelte Token-Polls.
- Behandelt `bad_verification_code`, `invalid_client` und `unauthorized_client` explizit.
- Fügt `x-xbl-contract-version: 1` zu Xbox User Authenticate und XSTS hinzu.
- Schreibt minimierte Auth-Diagnosen nach `%APPDATA%\dev.shadxw.launcher\logs\auth.log`. Gerätecodes, `device_code`, Access Tokens und Refresh Tokens werden nicht protokolliert.
- Keine neuen npm- oder Cargo-Abhängigkeiten.


## v0.5.6 – Forge, NeoForge und Mod-Kompatibilität

- Forge-Versionen werden aus der offiziellen Forge-Promotionsliste aufgelöst. Moderne Forge-Installer werden mit dem Client-Installationsmodus ausgeführt.
- Für Forge-Versionen vor 1.13 wird das Legacy-`versionInfo`-Profil aus dem Installer-Archiv gelesen; die im Profil aufgeführten Maven-Bibliotheken werden separat geladen.
- NeoForge-Versionen werden aus den offiziellen Maven-Metadaten passend zur Minecraft-Versionsreihe ausgewählt. Gibt es für den Patchstand keine stabile NeoForge-Version, zeigt Shadxw eine verständliche Fehlermeldung statt eine falsche Version zu installieren.
- Der Mod-Kompatibilitäts-Resolver erkennt Quell-JARs über Modrinths Hash-Endpunkt, sucht passende Releases für den Ziel-Loader und die Ziel-Minecraft-Version und löst erforderliche Projekt-Abhängigkeiten nach.
- Ziel-JARs werden vor dem Aktivieren heruntergeladen und über die Modrinth-SHA-1-Prüfsummen kontrolliert. Erst wenn die Downloads vollständig sind, werden die bisherigen Ziel-Mods in `.shadxw/mod-backups/` verschoben und die neue Sammlung aktiviert.
- Unbekannte oder nicht kompatible Quell-Mods werden mit Grund aufgelistet; das Quellprofil wird nie verändert.
- Zusätzliche Abhängigkeiten sind nicht nötig; der Patch verwendet die vorhandenen Rust-/Tauri-Abhängigkeiten.
