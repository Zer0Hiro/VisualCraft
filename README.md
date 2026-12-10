<div align="center">

<img src="packaging/icons/visualcraft-128.png" width="96" height="96" alt="VisualCraft icon">

# VisualCraft

**A fast, native diagram editor for UML, BPMN, flowcharts and more.**

One small binary. No Java, no account, no internet needed.

[![Release](https://img.shields.io/badge/release-v0.7.0-teal)](https://github.com/Zer0Hiro/VisualCraft/releases)
[![Built with Rust](https://img.shields.io/badge/built%20with-Rust-b7410e?logo=rust&logoColor=white)](https://www.rust-lang.org)
[![UI: egui](https://img.shields.io/badge/UI-egui-2b6cb0)](https://github.com/emilk/egui)
[![Windows](https://img.shields.io/badge/Windows-x64%20%7C%20x86-0078d4)](https://github.com/Zer0Hiro/VisualCraft/releases)
[![Linux](https://img.shields.io/badge/Linux-deb%20%7C%20rpm%20%7C%20Arch%20%7C%20tar.gz-e95420?logo=linux&logoColor=white)](https://github.com/Zer0Hiro/VisualCraft/releases)

[**Download**](https://github.com/Zer0Hiro/VisualCraft/releases) ·
[Features](#-features) ·
[Screenshots](#-screenshots) ·
[Install](#-install) ·
[Shortcuts](#keyboard-shortcuts) ·
[File formats](#-file-formats)

<br>

![VisualCraft showing a class diagram](docs/screenshots/class-diagram.png)

</div>

## ✨ Why VisualCraft

| | |
| --- | --- |
| ⚡ **Fast and light** | Written in Rust with [egui](https://github.com/emilk/egui). A native app, not a web page in a wrapper. |
| 📦 **One small binary** | Nothing else to install: no Java, no runtime, no browser. |
| 🔌 **Works offline** | No account, no sign-in, no cloud. Your diagrams are files on your computer. |
| 🧩 **79 diagram types** | UML, SysML, BPMN, ERD, C4, ArchiMate, flowcharts, wireframes and more, in 8 families. |
| 🔄 **Open formats** | Opens and saves Mermaid, PlantUML, draw.io, UML XMI and Graphviz DOT, and works with `.vpp` projects as well. |
| 🌗 **Light and dark** | Follows your system theme, or pick one. Interface size from 80 % to 200 %. |

## 🚀 Features

### 🎨 Canvas

- **Drag shapes** in from a searchable palette; each diagram type has its own shapes.
- **Connect, move and resize** shapes, with **snap to grid** and arrow-key nudging.
- **Align and arrange**: left, centre, right, top, middle, bottom, same width or height, even spacing, bring to front, send to back.
- **Tidy up layout** arranges a diagram automatically.
- **Connector styles**: Rectilinear, Oblique, Curve, Round Oblique and Round Rectilinear.
- **Sequence diagrams** with message types such as call, return, create, destroy and self message.
- **Undo and redo**, copy, cut, paste, duplicate and select all.
- **Alignment guides**: lines appear while dragging when a shape lines up with, or is evenly spaced from, its neighbours, and it snaps there (hold `Alt` to drop it freely).
- **Minimap**: a small overview in the corner of big diagrams; click or drag it to move around.
- **Live text editor** (`Ctrl T`): write Mermaid or PlantUML beside the canvas and watch the diagram follow, or edit the diagram and watch the text change.
- **Search** (`Ctrl F`): find classes, attributes, operations, descriptions and connector labels across every diagram.
- **Linked diagrams**: any shape can open another diagram (a package its class diagram, a use case its activity...). Click the small badge on the shape to open it, and go back with `Alt ←`.

### 🧾 Properties panel

- Edit names, **attributes** and **operations**.
- Set **colours** and **connector ends**.
- Rename a shape or connector in place with `F2`.

### 🔍 Zoom and pan

- Mouse wheel, touchpad pinch, or the zoom buttons.
- `Ctrl +`, `Ctrl -`, `Ctrl 0` for 100 % and `Ctrl 1` to fit the diagram.
- Optional "Scroll zooms" for touchpads: two-finger scrolling zooms and `Shift` + scroll pans.

### ⚙️ Settings

| Setting | Choices |
| --- | --- |
| Theme | System, Light, Dark |
| Interface size | 80 % to 200 % |
| Grid | Grid size, snapping on or off |
| Connectors | Connector style for new diagrams |
| Panels | Hide the sidebar (`Ctrl B`) or the properties panel (`Ctrl Alt B`) |
| Start-up | Reopen the last project |
| Autosave | Off, or 1, 2, 5 or 10 minutes: saves 10 seconds after your last change, and at the latest that many minutes after the first unsaved one |

### 📚 Diagram types

79 diagram types in 8 families. A built-in sample project shows bigger examples.

| Family | Count | Examples |
| --- | :---: | --- |
| **UML** | 15 | Class, Use Case, Sequence, Activity, State Machine, Component, Deployment |
| **SysML** | 7 | Block Definition, Internal Block, Requirement, Parametric |
| **Business** | 7 | BPMN Business Process, BPMN Conversation, CMMN Case, EPC |
| **Data** | 6 | Entity Relationship, ERD (Chen notation), Data Flow |
| **Software Architecture** | 11 | C4 System Context, Container, Component, Deployment; SoaML |
| **Enterprise Architecture** | 16 | ArchiMate layers, domains and relationships |
| **Wireframes & UI** | 9 | Web, Desktop, iPhone, iPad, Android, Wireflow |
| **General** | 8 | Flowchart, Mind Map, Organization Chart, PERT Chart |

<details>
<summary><b>See all 79 diagram types</b></summary>

<br>

**UML** — Activity, Class, Communication, Component, Composite Structure, Deployment, Information Flows, Interaction Overview, Object, Package, Profile, Sequence, State Machine, Timing, Use Case

**SysML** — Activity (SysML), Block Definition, Internal Block, Package (SysML), Parametric, Requirement, SysML Basic

**Business** — BPMN Business Process, BPMN Conversation, Business Motivation Model, CMMN Case, EPC, Fact, Process Map

**Data** — Data Flow, DFD (Gane-Sarson), DFD (Yourdon & Coad), DFD (Yourdon-DeMarco), Entity Relationship, ERD (Chen notation)

**Software Architecture** — C4 System Context, C4 System Landscape, C4 Container, C4 Component, C4 Deployment, C4 Dynamic, SoaML Service Categorization, SoaML Service Contract, SoaML Service Interface, SoaML Service Participant, SoaML Services Architecture

**Enterprise Architecture** — ArchiMate: Application Layer, Business Layer, Technology Layer, Motivation, Strategy, Physical, Implementation and Migration, Relationships; ArchiMate NEXT: Application, Business, Common, Technology, Strategy, Implementation and Migration domains, Motivation Elements, Relationships

**Wireframes & UI** — User Interface, User Interface (Web), Wireflow, Wireframe: Web, Desktop, iPhone, iPad, Android Phone, Android Tablet

**General** — Basic Shapes, Brainstorm, Breakdown Structure, Flowchart, Freehand Drawing, Mind Map, Organization Chart, PERT Chart

</details>

## 📸 Screenshots

| Class diagram | Activity diagram |
| :---: | :---: |
| ![Class diagram](docs/screenshots/class-diagram.png) | ![Activity diagram](docs/screenshots/activity-diagram.png) |
| **Sequence diagram** | **Use case diagram** |
| ![Sequence diagram](docs/screenshots/sequence-diagram.png) | ![Use case diagram](docs/screenshots/use-case-diagram.png) |

<div align="center">

**Dark mode**

![Dark mode](docs/screenshots/dark-mode.png)

</div>

## 📥 Install

Download the file for your system from the [**releases page**](https://github.com/Zer0Hiro/VisualCraft/releases).

| System | File | How to install |
| --- | --- | --- |
| 🪟 Windows 64-bit | `…-windows-x64.zip` | Unzip and run `VisualCraft.exe` |
| 🪟 Windows 32-bit | `…-windows-x86.zip` | Unzip and run `VisualCraft.exe` |
| 🐧 Debian, Ubuntu, Mint | `….deb` | `sudo apt install ./visualcraft_*.deb` |
| 🐧 Fedora, RHEL | `….rpm` | `sudo dnf install ./visualcraft-*.rpm` |
| 🐧 openSUSE | `….rpm` | `sudo zypper install ./visualcraft-*.rpm` |
| 🐧 Arch, Manjaro, EndeavourOS | `….pkg.tar.zst` | `sudo pacman -U ./visualcraft-*.pkg.tar.zst` |
| 🐧 Other Linux | `…-linux-x86_64.tar.gz` | Unpack and run `./visualcraft` |

Each release has a `SHA256SUMS.txt` to check your download against.

<a id="keyboard-shortcuts"></a>

## ⌨️ Keyboard shortcuts

<table>
<tr><td valign="top">

| File and view | |
| --- | --- |
| New diagram | `Ctrl N` |
| Open | `Ctrl O` |
| Save | `Ctrl S` |
| Save as | `Ctrl Shift S` |
| Find in all diagrams | `Ctrl F` |
| Live text editor | `Ctrl T` |
| Hide or show the sidebar | `Ctrl B` |
| Hide or show the properties panel | `Ctrl Alt B` |
| Zoom in / out | `Ctrl +` / `Ctrl -` |
| Zoom to 100 % | `Ctrl 0` |
| Fit the diagram | `Ctrl 1` |

</td><td valign="top">

| Editing | |
| --- | --- |
| Undo | `Ctrl Z` |
| Redo | `Ctrl Y` or `Ctrl Shift Z` |
| Copy / Cut / Paste | `Ctrl C` / `Ctrl X` / `Ctrl V` |
| Duplicate | `Ctrl D` |
| Select all | `Ctrl A` |
| Delete | `Delete` or `Backspace` |
| Rename | `F2` |
| Nudge the selection | Arrow keys |
| Clear the selection, back to the select tool | `Esc` |

</td></tr>
</table>

## 🔄 File formats

| Format | Extensions | Open | Save / export |
| --- | --- | :---: | :---: |
| VisualCraft project | `.vcraft` | ✅ | ✅ |
| Mermaid | `.mmd`, `.mermaid` | ✅ | ✅ |
| PlantUML | `.puml`, `.plantuml`, `.pu`, `.iuml` | ✅ | ✅ |
| draw.io / diagrams.net | `.drawio`, `.xml` | ✅ | ✅ |
| UML XMI | `.xmi`, `.uml`, `.xml` | ✅ | ✅ |
| Graphviz DOT | `.dot`, `.gv` | ✅ | ✅ |
| `.vpp` projects (also supported) | `.vpp` | ✅ | ✅ all diagrams |
| PNG image | `.png` | | ✅ |
| SVG image | `.svg` | | ✅ |
| PDF document | `.pdf` | | ✅ |
| SQL schema | `.sql`, `.ddl` | ✅ | |
| Java, Python, TypeScript source | `.java`, `.py`, `.ts`, `.tsx` | ✅ | ✅ starter code |

- **From code**: File > Import from code reads a Java, Python or TypeScript file or a whole folder and draws its class diagram; File > Export to code turns a class diagram into starter code.
- **From SQL**: open a `.sql` file with `CREATE TABLE` statements to get an ER diagram with its keys and relations.
- **PDF**: File > Export > PDF saves the current diagram or every diagram in one PDF, with real, selectable text.

Files are recognised by their content first, then by their extension. Text formats such as Mermaid, PlantUML and DOT carry no positions, so VisualCraft lays their shapes out for you when it opens them.

## 🧪 Status

The current version is **v0.7.0**. Found a problem or miss a feature? [Open an issue](https://github.com/Zer0Hiro/VisualCraft/issues).

<div align="center">
<br>

**[⬇ Download VisualCraft](https://github.com/Zer0Hiro/VisualCraft/releases)**

</div>
