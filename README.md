# <img src="public/icon.svg" alt="N" width="48" height="48" align="absmiddle"> ozzle

Nozzle is a desktop app for 3D printing. You describe a part in ordinary words, and Nozzle builds a mesh you can check, adjust, and send to a slicer.

![Nozzle when it opens, with an empty print plate](docs/open.png)

You type something like “a 60 mm box with a lid” or “a bracket for a 20 mm tube.” Nozzle makes the part, puts it on the print plate, and tells you whether it should print: size, wall thickness, overhangs, and whether it fits the bed. You can change a size, ask for a change in words, or point at the spot you want changed.

<p>
  <img src="docs/phone-case.png" alt="A pink phone case on the print plate after it was made" width="32%">
  <img src="docs/mechanical.png" alt="Two gears that turn together on the print plate" width="32%">
  <img src="docs/assembly-drawing.png" alt="A fork made from an assembly drawing, standing on the print plate" width="32%">
</p>

## What you can do

- Describe a part, or start from one of the examples on the empty plate.
- Watch the part appear while it is being written.
- Change sizes and colours with the fields on the right. The part updates without starting over.
- Add a picture, or drop a 3MF or STL file onto the plate.
- Ask for several pieces that fit together, or a lid that opens.
- Point at a face, a part, or an area, then say what should change there.
- Export a 3MF or an STL.

The built-in rules cover simple shapes: boxes, boxes with lids, plates, cylinders, tubes, cups, cones, balls, hex bars, washers, spacers, L brackets, and phone stands. For anything else, choose an agent or a model.

## Who writes the part

Next to the prompt you choose who writes the part.

- **An agent already on your computer.** Claude Code, Codex, Cursor, or Kimi. Nozzle uses the login you already have. Claude Code and Codex download a small adapter the first time you choose them. Settings can also add another ACP client by the command that starts it, such as `gemini --acp` or `opencode-ai acp`. Nozzle checks that command and its models before saving it, and shows the error if the CLI is missing or not signed in.
- **A model with an API key.** In Settings, add OpenAI, Anthropic, Google Gemini, OpenRouter, xAI, Mistral, DeepSeek, Groq, Ollama, LM Studio, or any OpenAI-compatible address. The key is stored in the system keychain, not in the project.
- **Built-in rules.** No account and no key. These only know the simple shapes listed above.

An agent or a model writes OpenSCAD. Nozzle builds that source itself, measures the mesh, and can send a problem back so the part gets corrected. You can let it revise the part up to three times.

## Install

Download the latest build from the [releases page](https://github.com/Bujupah/nozzle/releases), or build it yourself below. There is a disk image for Macs with Apple silicon and an installer for 64-bit Windows.

The builds are not signed with a developer certificate yet. macOS and Windows will warn you the first time you open a downloaded copy.

On macOS, open the disk image and drag Nozzle to Applications. If macOS says the app cannot be opened, right-click it and choose Open.

On Windows, run the installer. Windows 11 already includes WebView2, which the app needs.

## Use it

1. Leave the plate empty, or open a model.
2. Choose who writes the part.
3. Describe what you want, with sizes in millimetres when you know them.
4. Look at the plate, the print checks, and the sizes.
5. Export a 3MF for a slicer that can use colour, or an STL.

Pictures can be attached, pasted, or dropped. They are sent to the agent or the model, so that model needs to accept images. A 3MF or STL dropped on an empty plate opens as a part. Dropped during a conversation, it is attached so the part can use it.

Point with the toolbar button, or press S. Choose Surface, Part, or Area, then click the model. Up to four marks go with your next message. The built-in rules cannot use pictures, files, or marks.

## Menus and shortcuts

The desktop app has File, Edit, View, Go, Window, and Help. File starts a new chat, opens a model, and exports. Help lists the shortcuts, and so does ⌘/ or Ctrl+/.

| Key | Action |
| --- | --- |
| `Cmd N` or `Ctrl N` | New chat |
| `Cmd O` or `Ctrl O` | Open a 3MF or STL file |
| `Cmd E` or `Ctrl E` | Export 3MF |
| `Cmd ,` or `Ctrl ,` | Settings |
| `/` | Focus the prompt |
| `1` to `7` | Change view |
| `F` | Fit the part |
| `A` | Print layout or assembled |
| `Space` | Play or pause the motion |
| `O` | Show overhangs |
| `X` | Cut the part open |
| `M` | Measure between two points |
| `S` | Point at a place |
| `Esc` | Stop measuring, or close the section |
| `[` and `]` | Previous or next version |

## Build from source

You need Rust, pnpm, and Node.

```bash
pnpm install
pnpm tauri dev
```

On macOS the frontend scripts look for Homebrew's Node 26.15.1 first, then for `node` on `PATH`.

A Mac build goes to `target/release/bundle`:

```bash
pnpm tauri build --bundles app,dmg
```

A Windows build goes to `target\release\bundle\nsis`:

```bash
pnpm tauri build --bundles nsis
```

A Windows installer can also be built on macOS or Linux with [cargo-xwin](https://github.com/rust-cross/cargo-xwin), LLVM, and NSIS. cargo-xwin downloads Microsoft's Windows SDK, which has its own license terms. Without a UTF-8 locale, `makensis` can crash.

```bash
rustup target add x86_64-pc-windows-msvc
LC_ALL=en_US.UTF-8 pnpm tauri build --runner cargo-xwin --target x86_64-pc-windows-msvc --bundles nsis
```

To try the interface in a browser, without saving files:

```bash
cargo build -p nozzle-harness
pnpm dev
```

Then open http://127.0.0.1:1420.

## Command line

The same builder runs without the window:

```bash
cargo run -p nozzle-harness -- --prompt "80x50x4 plate with four M4 holes" --out artifacts
cargo run -p nozzle-harness -- --agent cursor --prompt "Cable clip for three 5 mm cables"
cargo run -p nozzle-harness -- --open bracket.3mf --out artifacts
```

`--agents` lists the agents on this computer. `--set-up <id>` downloads an adapter. For a model key outside the desktop app, set `NOZZLE_KEY_FILE` to a file Nozzle may write.

## For contributors

The window is in `src`. The desktop shell is in `src-tauri`. The builder is `crates/nozzle-harness`: it reads a prompt or OpenSCAD, builds the mesh with `manifold-rust`, checks it, and writes 3MF, STL, and the source.

`include`, `use`, `surface`, and function literals are not supported. `import()` reads a model you added to Nozzle. A source that uses `$assembled` describes how parts go together. `$t`, from 0 to 1, describes a motion. Nozzle checks that the parts do not pass through each other. It does not simulate forces or friction.

Agents run in an empty folder. Nozzle gives them no file or terminal access, and refuses the permissions they ask for. A built-in agent can be added by extending `KNOWN` in `crates/nozzle-harness/src/agents.rs`. Another ACP client can be added in Settings by its command.

```bash
cargo test
```

The logo is `src-tauri/icons/nozzle.svg`.

The website is in `website`, and is published from `master`. Its live plate is `site/plate.ts`, and shows parts that Nozzle builds from the sources in `site/parts`. After changing either, make them again:

```bash
cargo build -p nozzle-harness
node site/build.ts
```

To make a release, raise the version in `Cargo.toml`, `package.json`, and `src-tauri/tauri.conf.json`, and change the download buttons in `website/index.html` to match. A pull request that changes the version tries both builds. Pushing a tag such as `v0.2.0` builds them again and puts them in a draft release, to check and publish by hand. Publish it before the website change reaches `master`, or the buttons lead nowhere.

<a href="https://www.opensourcealternatives.to"><img src="https://www.opensourcealternatives.to/badge-osa.svg" alt="As seen on Open Source Alternatives"></a>
