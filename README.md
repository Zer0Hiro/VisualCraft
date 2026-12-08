# VisualCraft

A lightweight, modern diagram editor written in Rust with [egui](https://github.com/emilk/egui).
It draws UML, BPMN, flowcharts and more, and opens and saves `.vpp` projects.

![VisualCraft showing a class diagram](docs/screenshots/class-diagram.png)

## What it looks like

| Class diagram | Activity / process diagram |
| --- | --- |
| ![Class diagram](docs/screenshots/class-diagram.png) | ![Activity diagram](docs/screenshots/activity-diagram.png) |
| **Sequence diagram** | **Dark mode** |
| ![Sequence diagram](docs/screenshots/sequence-diagram.png) | ![Dark mode](docs/screenshots/dark-mode.png) |
| **Use case diagram** | |
| ![Use case diagram](docs/screenshots/use-case-diagram.png) | |

## Features

- **Many diagram types**: class, use case, sequence, activity, BPMN, flowchart, wireframes and more, each with its own searchable shape palette.
- **Edit on a canvas**: drag shapes in from the sidebar, connect them, move, resize, snap to grid, align and arrange, undo and redo.
- **Properties panel** for names, attributes, operations, colours and connector ends.
- **Zoom and pan** with the mouse wheel, touchpad pinch or the zoom buttons (`Ctrl +`, `Ctrl -`, `Ctrl 0`, `Ctrl 1` to fit).
- **Open**: VisualCraft projects (`.vcraft`), `.vpp` projects, Mermaid, PlantUML, draw.io / diagrams.net, UML XMI and Graphviz DOT.
- **Save and export**: VisualCraft project, `.vpp` project (all diagrams), PNG, SVG, Mermaid, PlantUML, draw.io, XMI and DOT.
- **Settings**: theme (System, Light, Dark), interface size (80–200 %), grid size and snapping, connector style for new diagrams, show or hide the sidebar (`Ctrl B`) and the properties panel (`Ctrl Alt B`), reopen the last project at start, and autosave.

## Install

Download the file for your system from the [latest release](https://github.com/Zer0Hiro/VisualCraft/releases).

| System | File | How to install |
| --- | --- | --- |
| Windows 64-bit | `…-windows-x64.zip` | Unzip and run `VisualCraft.exe` |
| Windows 32-bit | `…-windows-x86.zip` | Unzip and run `VisualCraft.exe` |
| Debian, Ubuntu, Mint | `….deb` | `sudo apt install ./visualcraft_*.deb` |
| Fedora, RHEL | `….rpm` | `sudo dnf install ./visualcraft-*.rpm` |
| openSUSE | `….rpm` | `sudo zypper install ./visualcraft-*.rpm` |
| Arch, Manjaro, EndeavourOS | `….pkg.tar.zst` | `sudo pacman -U ./visualcraft-*.pkg.tar.zst` |
| Other Linux | `…-linux-x86_64.tar.gz` | Unpack and run `./visualcraft` |
