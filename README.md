<div align="center">

<img src="packaging/icons/visualcraft-128.png" width="96" height="96" alt="VisualCraft icon">

# VisualCraft

**A fast, native diagram editor for UML, BPMN, flowcharts and more.**

One small app. No Java, no account, no internet needed.

[![Release](https://img.shields.io/badge/release-v0.8.3-4667e0)](https://github.com/Zer0Hiro/VisualCraft/releases)
[![Built with Rust](https://img.shields.io/badge/built%20with-Rust-b7410e?logo=rust&logoColor=white)](https://www.rust-lang.org)
[![Windows](https://img.shields.io/badge/Windows-x64%20%7C%20x86-0078d4)](https://github.com/Zer0Hiro/VisualCraft/releases)
[![Linux](https://img.shields.io/badge/Linux-deb%20%7C%20rpm%20%7C%20Arch%20%7C%20tar.gz-e95420?logo=linux&logoColor=white)](https://github.com/Zer0Hiro/VisualCraft/releases)

[**Download**](https://github.com/Zer0Hiro/VisualCraft/releases) ·
[Features](#-features) ·
[Screenshots](#-screenshots) ·
[Install](#-install) ·
[Shortcuts](#%EF%B8%8F-keyboard-shortcuts) ·
[AI agents](#-ai-agents-mcp) ·
[File formats](#-file-formats)

<br>

![VisualCraft in its default look, Mono dark with the grid, showing a class diagram](docs/screenshots/mono.png)

</div>

## ✨ Features

- **79 diagram types** in 8 families: UML, SysML, BPMN, ERD, C4, ArchiMate, flowcharts, wireframes and more.
- **Draw quickly**: drag shapes from a searchable palette, connect, move and resize them, with snap to grid, alignment guides and automatic layout.
- **Five connector styles**: Rectilinear, Oblique, Curve, Round Oblique and Round Rectilinear.
- **Search everything** (`Ctrl F`): classes, attributes, operations, descriptions and labels across all diagrams.
- **Linked diagrams**: a shape can open another diagram, and shapes with the same name lead to each other (`Ctrl` + click). Go back with `Alt ←`.
- **Live text editor** (`Ctrl T`): write Mermaid or PlantUML beside the canvas and watch the diagram follow.
- **Minimap** for big diagrams, undo and redo, copy and paste, autosave.
- **From code and back**: draw a class diagram from Java, Python or TypeScript, or turn one into starter code. Open a `.sql` file to get an ER diagram.
- **Three styles, light and dark**: it starts in **Mono** dark with the dot grid on, a calm black-and-white look where plain shapes are a neutral grey. Switch to Mono light, the colourful Soft, or [Catppuccin](https://catppuccin.com) (Latte and Mocha) in Settings, with short animations (turn them off with *Reduce motion* in Settings) and interface sizes from 80 % to 200 %.
- **Your layout**: a slim icon rail, a resizable shapes list, and a properties bar you can drag wider, hide, or snap to the left, the right or the bottom.
- **AI agents welcome**: a built-in MCP server lets Claude, Cursor and other agents draw and edit your diagrams.
- **Works offline**: your diagrams are plain files on your computer.

## 📸 Screenshots

The default look: Mono, dark, with the grid on.

| Class diagram | Activity diagram |
| :---: | :---: |
| ![Class diagram](docs/screenshots/class-diagram.png) | ![Activity diagram](docs/screenshots/activity-diagram.png) |
| **Sequence diagram** | **Use case diagram** |
| ![Sequence diagram](docs/screenshots/sequence-diagram.png) | ![Use case diagram](docs/screenshots/use-case-diagram.png) |

| Mono, light | Soft |
| :---: | :---: |
| ![Mono style, light](docs/screenshots/mono-light.png) | ![Soft style](docs/screenshots/soft.png) |
| **Catppuccin Mocha** | |
| ![Catppuccin Mocha](docs/screenshots/catppuccin.png) | |

## 📥 Install

Download the file for your system from the [**releases page**](https://github.com/Zer0Hiro/VisualCraft/releases).

| System | File | How to install |
| --- | --- | --- |
| 🪟 Windows | `…-windows-x64.zip` (or `-x86`) | Unzip and run `VisualCraft.exe` |
| 🐧 Debian, Ubuntu, Mint | `….deb` | `sudo apt install ./visualcraft_*.deb` |
| 🐧 Fedora, RHEL, openSUSE | `….rpm` | `sudo dnf install ./visualcraft-*.rpm` |
| 🐧 Arch, Manjaro | `….pkg.tar.zst` | `sudo pacman -U ./visualcraft-*.pkg.tar.zst` |
| 🐧 Other Linux | `…-linux-x86_64.tar.gz` | Unpack and run `./visualcraft` |

The app can update itself from the releases page.

## ⌨️ Keyboard shortcuts

See them all with the keyboard icon on the left rail or **Help > Keyboard shortcuts** (`Ctrl /`), where any of them can be changed to other keys.

| File and view | | Editing | |
| --- | --- | --- | --- |
| New diagram | `Ctrl N` | Undo / Redo | `Ctrl Z` / `Ctrl Y` |
| Open / Save / Export | `Ctrl O` / `Ctrl S` / `Ctrl E` | Copy / Cut / Paste | `Ctrl C` / `Ctrl X` / `Ctrl V` |
| Find | `Ctrl F` | Duplicate | `Ctrl D` |
| Live text editor | `Ctrl T` | Select all | `Ctrl A` |
| All shortcuts | `Ctrl /` | | |
| Sidebar / Properties | `Ctrl B` / `Ctrl Alt B` | Rename | `F2` |
| Zoom in / out | `Ctrl +` / `Ctrl -` | Delete | `Delete` |
| 100 % / Fit | `Ctrl 0` / `Ctrl 1` | Nudge | Arrow keys |

## 🤖 AI agents (MCP)

VisualCraft has a built-in [MCP](https://modelcontextprotocol.io) server, so an AI agent can make and change diagrams for you. Add it to your agent's MCP settings:

```json
{
  "mcpServers": {
    "visualcraft": { "command": "visualcraft", "args": ["mcp"] }
  }
}
```

On Windows use the full path to `VisualCraft.exe` as the command. With Claude Code: `claude mcp add visualcraft -- visualcraft mcp`.

The agent can list diagram types and shapes, create projects and diagrams, add, change, connect and delete shapes, lay a diagram out, read Mermaid, PlantUML, DOT, draw.io, XMI or SQL, and export to text, SVG or PDF. It works on `.vcraft` files, so open the same file in the app to see the result.

## 🔄 File formats

| Format | Open | Save |
| --- | :---: | :---: |
| VisualCraft project (`.vcraft`) | ✅ | ✅ |
| Mermaid, PlantUML, draw.io, UML XMI, Graphviz DOT | ✅ | ✅ |
| Java, Python, TypeScript | ✅ | ✅ starter code |
| SQL schema (`.sql`) | ✅ | |
| PNG, SVG, PDF | | ✅ |

Works with `.vpp` projects as well.

<div align="center">
<br>

Found a problem or miss a feature? [Open an issue](https://github.com/Zer0Hiro/VisualCraft/issues).

**[⬇ Download VisualCraft](https://github.com/Zer0Hiro/VisualCraft/releases)**

</div>
