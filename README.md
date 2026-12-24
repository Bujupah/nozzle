# Nozzle

Desktop CAD agent: describe a part, get a printable mesh.

## How it works

1. You choose what writes the part next to the prompt:
   - **An agent on your computer**, through the [Agent Client Protocol](https://agentclientprotocol.com). It uses the login you already have, so Nozzle needs no API key.
   - **A model with an API key**, added in Settings. OpenAI, Anthropic, Google Gemini, OpenRouter, xAI, Mistral, DeepSeek, Groq, Ollama, LM Studio, and any OpenAI-compatible address.
   - **Built-in rules**, which work without an agent but only know boxes, enclosures with lids, plates, cylinders, tubes, cups, cones, balls, hex bars, washers, spacers, L brackets and phone stands.
2. Either way the part is OpenSCAD source. `crates/nozzle-harness` compiles it with its own interpreter and exact booleans (`manifold-rust`). `import()` reads models you added to Nozzle. `include`, `use`, `surface` and function literals are not supported.
3. While an agent or a model writes the source, Nozzle builds what is finished so far and shows the part growing on the plate.
4. The mesh is measured and checked for printing.
   - An agent gets build errors back to correct. After a build it gets the measurements and a picture from four sides, and can send a corrected version, up to three per message.
   - The built-in rules apply a known fix as a new version.
5. The Tauri app in `src-tauri` streams each step to the React and Three.js interface in `src`.

Top-level numbers in the source become size fields, and top-level colors become color fields. Changing one edits the source directly, without the agent.

## Pictures, models, colors and assemblies

- **Pictures** can be added, pasted or dropped into the prompt. They go to the agent, so the agent and its model must accept images.
- **3MF and STL files** dropped on an empty plate open as a part you can scale, export or ask an agent to change. In a conversation they are attached to the message instead. Files are kept in `models` in Nozzle's data folder. Files with more than a million triangles are refused.
- **Colors** set with `color()` show on the plate and are written into the 3MF as `basematerials`. STL has no colors.
- **Assemblies**: a source that uses `$assembled` describes how its parts go together, and one that also uses `$t` (0 to 1) describes how they move. Nozzle poses the parts in up to 25 steps and reports where they overlap. This checks shapes only, not forces or friction.
- **Point** (S) marks a surface, a part, or an area. Up to four marks go with the next message, with a picture of the plate when the model can look at pictures. The built-in rules cannot use marks.

Events: `attempt_started`, `agent_activity`, `agent_text`, `part_grew`, `agent_message`, `tool_refused`, `spec_parsed`, `code_generated`, `compile_ok`, `compile_err`, `assembly_checked`, `mesh_report`, `vision_critique`, `version_ready`, `artifact_ready`, `needs_input`, `job_finished`. `vision_critique` carries the print checks, which are rules applied to the measured mesh. `part_grew` is the part as far as it has been written.

## Models with an API key

Settings keeps each connection in `models.json` in Nozzle's data folder. The key itself goes in the system keychain: Keychain on macOS, Credential Manager on Windows. The command line and the browser preview read keys from the file named by `NOZZLE_KEY_FILE` instead, and that file is created with mode 0600. A key is never written into `models.json`, and it is never shown again after it is saved.

A key may be sent over plain `http` only to this computer or a private network. Settings can also limit how many times a model revises its part, because each revision costs tokens.

## Menus

The desktop app has the usual menus. File starts a new chat, opens a model, exports, and deletes a chat. Edit copies the source and points at a place. View changes the camera and the print checks. Go moves between versions and chats. Help opens the project on GitHub. Keyboard shortcuts are listed with ⌘/ or Ctrl+/.

## Agents

| Agent | Before first use |
| --- | --- |
| Claude Code, Codex | Choosing it downloads its ACP adapter with npm into Nozzle's data folder. Needs a working Node. |
| Cursor | Sign in with `cursor-agent login`. |
| Kimi | Sign in with `kimi login`. |
| Gemini CLI, GitHub Copilot, Goose | Listed when installed, but not tested yet. |

Agents run in an empty folder. Nozzle offers them no file or terminal access and refuses every permission they ask for. To add an agent, extend `KNOWN` in `crates/nozzle-harness/src/agents.rs`.

## Run

Needs Rust, pnpm and a working Node. On Windows it also needs the [Tauri prerequisites](https://tauri.app/start/prerequisites/): the Microsoft C++ build tools and WebView2, which Windows 11 already has.

```bash
pnpm install
pnpm tauri dev
```

On macOS the frontend scripts look for Homebrew's Node 26.15.1 first, then for `node` on `PATH`. `src-tauri/tauri.macos.conf.json` points Tauri at them.

## Build

On macOS, into `target/release/bundle`:

```bash
pnpm tauri build --bundles app,dmg
```

On Windows, into `target\release\bundle\nsis`:

```bash
pnpm tauri build --bundles nsis
```

A Windows installer can also be built on macOS or Linux with [cargo-xwin](https://github.com/rust-cross/cargo-xwin), LLVM (for `llvm-rc` and `lld-link`) and NSIS on `PATH`. cargo-xwin downloads Microsoft's Windows SDK, which has its own license terms. Without a UTF-8 locale, `makensis` crashes with `std::bad_alloc`.

```bash
rustup target add x86_64-pc-windows-msvc
LC_ALL=en_US.UTF-8 pnpm tauri build --runner cargo-xwin --target x86_64-pc-windows-msvc --bundles nsis
```

The builds have no developer certificate. macOS and Windows warn before opening a downloaded copy until the builds are signed with your own certificates.

The logo is `src-tauri/icons/nozzle.svg`, also copied to `public/icon.svg` and `src/components/Logo.tsx`. `nozzle-macos.svg` is the same drawing with the margin macOS expects. After changing them, run `pnpm tauri icon src-tauri/icons/nozzle.svg`, then run `pnpm tauri icon src-tauri/icons/nozzle-macos.svg -o /tmp/nozzle-icons` and copy only `icon.icns` from there into `src-tauri/icons`.

Use the harness without the app:

```bash
cargo run -p nozzle-harness -- --prompt "80x50x4 plate with four M4 holes" --out artifacts
```

Add a model connection from the command line after setting `NOZZLE_KEY_FILE`. `--connections` lists them, and `--models api:…` lists that connection's models.

Use an agent from the command line, with `--agents` to list them and `--set-up <id>` to download an adapter:

```bash
cargo run -p nozzle-harness -- --agent cursor --prompt "Cable clip for three 5 mm cables"
```

Open a model, or keep one for `import()`:

```bash
cargo run -p nozzle-harness -- --open bracket.3mf --out artifacts
cargo run -p nozzle-harness -- --keep bracket.3mf
```

Build in the browser without saving files: run `cargo build -p nozzle-harness`, then `pnpm dev`, and open http://127.0.0.1:1420.

## Test

```bash
cargo test
```

## Shortcuts

| Key | Action |
| --- | --- |
| `Cmd N` or `Ctrl N` | New part |
| `Cmd O` or `Ctrl O` | Open a 3MF or STL file |
| `Cmd E` or `Ctrl E` | Export 3MF |
| `/` | Focus the prompt |
| `1` to `7` | Change view |
| `F` | Fit the part |
| `A` | Print layout or assembled |
| `Space` | Play or pause the motion |
| `O` | Show overhangs |
| `X` | Cut the part open |
| `M` | Measure between two points |
| `Esc` | Stop measuring, or close the section |
| `[` and `]` | Previous or next version |
