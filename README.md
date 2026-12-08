# VisualCraft

A lightweight, modern diagram editor written in Rust with [egui](https://github.com/emilk/egui).
It draws UML, BPMN, flowcharts and more, and can open and save Visual Paradigm projects (`.vpp`).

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

- **Many diagram types**: class, use case, sequence, activity, BPMN, flowchart, wireframes and more, each with its own shape palette (searchable).
- **Edit on a canvas**: drag shapes in from the sidebar, connect them, move, resize, snap to grid, align and arrange, undo and redo.
- **Properties panel** for names, attributes, operations, colours and connector ends.
- **Zoom and pan** with the mouse wheel, touchpad pinch, or the zoom buttons in the status bar (`Ctrl +`, `Ctrl -`, `Ctrl 0`, `Ctrl 1` to fit).
- **Light and dark themes**, in a flat, edge-to-edge layout: white panels parted by hairlines, a light dotted canvas and a teal selection colour.
- **Open**: VisualCraft projects (`.vcraft`), Visual Paradigm (`.vpp`), Mermaid, PlantUML, draw.io / diagrams.net, UML XMI and Graphviz DOT.
- **Save and export**: VisualCraft project, Visual Paradigm project (`.vpp`, all diagrams), PNG, SVG, Mermaid, PlantUML, draw.io, XMI and DOT.
- **Settings** (gear button or View → Settings…): theme (System, Light, Dark), interface size (80–200 %), grid size and snapping, connector style for new diagrams, show or hide the sidebar (`Ctrl B`) and the properties panel (`Ctrl Alt B`), reopen the last project at start, and autosave for VisualCraft projects.

## Build and run

You need a recent stable [Rust](https://rustup.rs) toolchain.

```sh
cargo run --release
```

Open a file straight away, pick a diagram by its whole name (any case; `*` and `?` work as wildcards, as in Visual Paradigm's command line), or start in dark mode:

```sh
cargo run --release -- my-project.vcraft --diagram "Online shop*" --dark
```

Run the tests:

```sh
cargo test --release
```

## Making the screenshots

The pictures above come from the app itself, taken with the window filling a 2880×1800 screen:

```sh
./target/release/visualcraft --diagram "Library*" --screenshot docs/screenshots/class-diagram.png
./target/release/visualcraft --diagram "Returning*" --screenshot docs/screenshots/activity-diagram.png
./target/release/visualcraft --diagram "Borrowing*" --screenshot docs/screenshots/sequence-diagram.png
./target/release/visualcraft --diagram "Shopper use cases" --screenshot docs/screenshots/use-case-diagram.png
./target/release/visualcraft --dark --diagram "Borrowing*" --screenshot docs/screenshots/dark-mode.png
```

## Notes

- How VisualCraft matches Visual Paradigm's behaviour (zoom steps, default sizes, the `.vpp` format and so on) is written down in [MECHANICS.md](MECHANICS.md) and [mechanics.json](mechanics.json).
- Saving over an existing `.vpp` replaces the whole file, so keep a copy of important projects.
