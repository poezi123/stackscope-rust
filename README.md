# StackScope – Rust Stack Visualizer

Version 0.1.0 · local VS Code extension · static x86-64 ELF analysis

StackScope opens a stack-frame diagram beside C, C++ or Rust source code. The analysis engine is Rust (standard library only). A minimal JavaScript extension-host bridge and an HTML/CSS renderer connect the engine to VS Code. No target program is executed during analysis; no runtime memory, telemetry or network service is used.

## Voraussetzungen

- Linux (oder ein Linux-Workspace via VS Code Remote SSH/WSL). Analysiert werden ausschließlich Little-Endian x86-64 ELF-Executables oder Shared Libraries.
- VS Code 1.85+.
- Rust/Cargo 1.70+ und ein funktionierender lokaler C-Linker für die Engine.
- GNU `readelf` (Paket `binutils`), vorzugsweise aktuelle Version mit `--wide` und `--debug-dump=no-follow-links`.
- Für die Beispiele GCC/Clang, optional G++.

Debian/Ubuntu: `sudo apt install build-essential binutils cargo` (wenn die Distribution ein ausreichend neues Cargo anbietet). Arch: `sudo pacman -S --needed base-devel binutils rust` (alternativ eine bereits vorhandene Rustup-Installation verwenden; nicht beide konkurrierenden Toolchains installieren).

## Installation

1. Die mitgelieferte `.vsix` über `Extensions: Install from VSIX...` installieren oder im Terminal:
   ```sh
   code --install-extension stackscope-rust-0.1.0.vsix
   ```
2. In einem **vertrauenswürdigen Linux-Workspace** `Ctrl+Shift+P` öffnen und `StackScope: Build Rust Engine` ausführen. Die Engine wird lokal und offline mit Cargo gebaut. Es sind keine externen Rust-Crates nötig. Der erste Analyseaufruf fragt alternativ, ob die Engine gebaut werden soll.
3. Einen eigenen C/C++/Rust-Code mit Debug-Informationen kompilieren, beispielsweise im entpackten Quellcode-Ordner:
   ```sh
   gcc -g -O0 -fno-omit-frame-pointer examples/demo.c -o examples/demo
   ```
4. `examples/demo.c` im Editor öffnen. `Ctrl+Shift+P` → `StackScope: Select Executable and Open` → `examples/demo` auswählen → Funktion `demo` auswählen.
5. Das Stack-Diagramm erscheint neben dem Code. Wenn eine Quellcodezeile eindeutig in der DWARF-Line-Table gefunden wird, folgt die Ansicht der Funktion. Andernfalls bleibt die vorige Ansicht sichtbar und wird im Titel als solche gekennzeichnet.

C++:
```sh
g++ -g -O0 -fno-omit-frame-pointer examples/demo.cpp -o examples/demo_cpp
```
Rust:
```sh
rustc -C debuginfo=2 -C opt-level=0 -C force-frame-pointers=yes examples/demo.rs -o examples/demo_rust
```
Rust/Cargo-Projekte: Debug-Build (`cargo build`), bei Bedarf mit `RUSTFLAGS="-C force-frame-pointers=yes" cargo build`. Kein `strip` und für die erste Version kein Split-DWARF. Wähle die tatsächlich erzeugte ELF-Datei, nicht die Quelldatei.

## Befehle

| Command Palette | Funktion |
|---|---|
| `StackScope: Select Executable and Open` | ELF auswählen und Funktion öffnen |
| `StackScope: Choose Function` | Alle unterstützten kompilierten Funktionen durchsuchen |
| `StackScope: Show Stack at Cursor` | Erste in der Line-Table eingetragene PC-Adresse der eindeutigen Quellcodezeile verwenden; andernfalls manuelle Auswahl |
| `StackScope: Refresh Executable` | Nach einem Neubau Cache verwerfen und neu einlesen |
| `StackScope: Build Rust Engine` | Analyseprogramm lokal offline kompilieren |

`stackscope.followCursor` (Standard `true`) steuert das automatische Folgen. `stackscope.enginePath` kann in den **Benutzereinstellungen** auf eine eigene absolute Engine-Binary zeigen.

## Was wird dargestellt?

- Variablen, Parameter, Arrays und unterstützte Struct-/Class-Member inklusive Größe und relativen Byte-Offsets.
- Signed Offsets in Hex und Dezimal relativ zur DWARF-Frame-Basis, CFA, RBP oder RSP, soweit mathematisch ableitbar.
- Unwind-Slots für Return Address und unterstützte gespeicherte Register, **nur wenn CFI eine Speicherregel liefert**.
- Ein schematisches Stack-Diagramm von hohen zu niedrigen Adressen. Lücken sind *nicht beschriebene Bereiche*, nicht nachgewiesenes Padding. Überlappungen werden markiert.
- DWARF-Rohausdruck, Quellzeile, typisierte Größe, gewählte ELF-PC-Adresse und PC-Intervall der gewählten CFI-Regel.
- Verschachtelte, ausklappbare Struct-Member mit Offset innerhalb des Objekts.

Beispiel: Wenn `DW_OP_fbreg: -64` relativ zur CFA gespeichert ist und die Unwind-Regel `CFA = RBP + 16` lautet, ist der RBP-Offset `-64 + 16 = -48 = -0x30`. Ohne passende CFA-Regel wird die Umrechnung nicht geraten. Der Wert kann sich mit Compiler, Optimierung und Programmpunkt ändern.

## Technische Grenzen / Status

Diese erste Version ist **statisch**, kein Debugger und kein Live-Memory-Viewer. Die automatische Ansicht benutzt eine repräsentative CFI-Zeile mit möglichst langer PC-Abdeckung. Der explizite Cursor-Befehl benutzt die erste der Quellzeile zugeordnete PC-Adresse; er kennt keinen tatsächlichen Laufzeit-PC. Variablen können uninitialisiert oder außerhalb ihrer Lebensdauer sein. Es wird keine vollständige Stack-Allokationsgröße oder ein RSP-Offset geraten, falls dieser nicht aus der CFI folgt. Unwind-Regeln ohne explizite FDE-Zeilen werden nicht aus CIE-Regeln rekonstruiert. Stack-Canaries sind nicht als solche nachgewiesen. Keine Registerwerte, Speicherinhalte, ASLR-Adressen oder Heap-Layouts.

Unterstützt werden einfache `DW_OP_fbreg`, `DW_OP_breg6/7` und Frame-Basen `DW_OP_call_frame_cfa`, `DW_OP_reg6/7`, `DW_OP_breg6/7`. Komplexe DWARF-Ausdrücke, location lists, split DWARF, disjunkte Funktionsbereiche, Inline-Frames, variable-size arrays, Bitfields und dynamische Member-Offsets sind nicht vollständig unterstützt. Optimierte Builds (`-O2`, `--release`) werden folglich nur teilweise dargestellt. Typedefs und einfache statische Array-Dimensionen werden aufgelöst. Die Auflösung von Members ist auf drei Ebenen und 500 Einträge pro Frame begrenzt. DWARF-Namen und Typen werden nicht demangled; C++-Namensräume/Überladungen können über PC und DIE-ID unterschieden werden. Source-Mapping ist bewusst konservativ; nicht alle Rust/C++-Header- oder Remapping-Szenarien werden automatisch erkannt.

GNU readelf wird mit festem Locale und deaktiviertem Debug-Link-Following aufgerufen; die Ausgabe wird in Rust geparst. Große Debug-Binaries können teuer sein. Nur vertrauenswürdige lokale ELF-Dateien analysieren, readelf aktuell halten. Es gibt keine Garantie für vollständige oder fehlerfreie Analyse beliebiger/malformer DWARF-Daten.

**Verifikationsstatus dieser Lieferung:** JS-Syntaxprüfungen und vier Renderer-Tests erfolgreich. Die DWARF-/CFI-Ausgabe von echten GCC- und Clang-Builds wurde geprüft. Die Lieferumgebung hatte weder Rust/Cargo noch VS Code und keinen Zugriff auf die Rust-Downloadserver. Die Rust-Engine konnte deshalb dort nicht kompiliert oder ausgeführt werden, und die VSIX-Installation konnte nicht praktisch getestet werden. Die Rust- und Integrationstests sind enthalten, aber nicht als bestanden zu verstehen. Die mitgelieferte VSIX enthält Rust-Quellcode, keine vorkompilierte native Binary.

## Entwickeln und testen

```sh
# Rust engine bauen und Unit-Tests ausführen (offline):
cargo build --manifest-path engine/Cargo.toml --release --locked --offline
cargo test --manifest-path engine/Cargo.toml --locked --offline
# UI-Tests (keine npm dependencies; Node.js 18+):
node --test tests/render.test.js
# Integrationstests mit echten Beispiel-ELFs:
python3 tests/integration.py
```

Öffne den Projektordner in VS Code und drücke F5 (Extension Development Host). Die Rust-CLI ist auch separat nutzbar:

```sh
engine/target/release/stackscope-engine catalog "$PWD/examples/demo" "$PWD/examples/demo.c"
# Die angezeigte DIE-ID (nicht die PC-Adresse) einsetzen:
engine/target/release/stackscope-engine frame "$PWD/examples/demo" 0xDIE_ID
# Optional als drittes Argument einen ELF-PC innerhalb der Funktion angeben.
```

Offline-Paket erzeugen:
```sh
python3 scripts/package.py
```
Alternativ mit dem offiziellen Packager (falls `vsce` bereits installiert ist): `vsce package --allow-missing-repository --no-dependencies`.

## Architektur

```text
VS Code extension host (extension.js)
        │ execFile, JSON
        ▼
Rust: stackscope-engine (engine/src/main.rs)
        │ GNU readelf, keine Ausführung der Zielbinary
        ├── .debug_info: DIEs, Typen, Locations
        ├── .debug_line: Source/PC-Zuordnung
        └── .eh_frame / .debug_frame: CFI
        │
        ▼
VS Code Webview (render.js + media/stack.css)
```

Quellen: [VS Code Webview API](https://code.visualstudio.com/api/extension-guides/webview), [VS Code VSIX packaging](https://code.visualstudio.com/api/working-with-extensions/publishing-extension), [DWARF v5](https://dwarfstd.org/doc/DWARF5.pdf).

MIT license.
