use std::process::Command;
use std::sync::Mutex;

use serde::Deserialize;
use tauri::menu::{
    AboutMetadata, CheckMenuItemBuilder, Menu, MenuBuilder, MenuItemBuilder, PredefinedMenuItem,
    SubmenuBuilder,
};
use tauri::{AppHandle, Emitter, Manager, Runtime};

const GITHUB: &str = "https://github.com/Bujupah/nozzle";

/// What the window last said about the menus.
#[derive(Default)]
pub struct MenuState(pub Mutex<ViewState>);

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct ViewState {
    pub recent: Vec<Recent>,
    pub has_part: bool,
    pub busy: bool,
    pub assembled: bool,
    pub overhang: bool,
    pub section: bool,
    pub measure: bool,
    pub point: bool,
    pub compare: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Recent {
    pub id: String,
    pub title: String,
}

pub fn install<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<()> {
    app.manage(MenuState::default());
    let menu = build(app, &ViewState::default())?;
    app.set_menu(menu)?;
    app.on_menu_event(|app, event| {
        let id = event.id().0.clone();
        if let Some(url) = link(&id) {
            let _ = open_url(url);
            return;
        }
        let _ = app.emit("menu", id);
    });
    Ok(())
}

#[tauri::command]
pub fn set_menu_state(app: AppHandle, state: ViewState) -> Result<(), String> {
    let menu = build(&app, &state).map_err(|e| e.to_string())?;
    app.set_menu(menu).map_err(|e| e.to_string())?;
    if let Ok(mut slot) = app.state::<MenuState>().0.lock() {
        *slot = state;
    }
    Ok(())
}

fn build<R: Runtime>(app: &AppHandle<R>, state: &ViewState) -> tauri::Result<Menu<R>> {
    let item = |id: &str, text: &str, accel: Option<&str>, enabled: bool| {
        let mut item = MenuItemBuilder::with_id(id, text).enabled(enabled);
        if let Some(accel) = accel {
            item = item.accelerator(accel);
        }
        item.build(app)
    };
    let check = |id: &str, text: &str, accel: Option<&str>, on: bool, enabled: bool| {
        let mut item = CheckMenuItemBuilder::with_id(id, text).checked(on).enabled(enabled);
        if let Some(accel) = accel {
            item = item.accelerator(accel);
        }
        item.build(app)
    };

    let mut recent = SubmenuBuilder::new(app, "Open Recent");
    if state.recent.is_empty() {
        recent = recent.item(&item("recent-empty", "No Recent Chats", None, false)?);
    } else {
        for chat in state.recent.iter().take(8) {
            recent = recent.item(&item(&format!("recent:{}", chat.id), &chat.title, None, true)?);
        }
    }
    let recent = recent.build()?;

    let mut file = SubmenuBuilder::new(app, "File")
        .item(&item("new", "New Chat", Some("CmdOrCtrl+N"), !state.busy)?)
        .item(&item("open", "Open…", Some("CmdOrCtrl+O"), !state.busy)?)
        .item(&recent)
        .separator()
        .item(&item("attach-picture", "Attach Picture…", None, !state.busy)?)
        .item(&item("attach-model", "Attach Model…", None, !state.busy)?)
        .separator()
        .item(&item("export-3mf", "Export 3MF…", Some("CmdOrCtrl+E"), state.has_part && !state.busy)?)
        .item(&item(
            "export-stl",
            "Export STL…",
            Some("CmdOrCtrl+Shift+E"),
            state.has_part && !state.busy,
        )?)
        .item(&item("export-scad", "Export OpenSCAD Source…", None, state.has_part)?)
        .item(&item("reveal", "Show Files in Folder", None, state.has_part)?)
        .separator()
        .item(&item("delete-chat", "Delete Chat", None, state.has_part && !state.busy)?);
    #[cfg(not(target_os = "macos"))]
    {
        file = file
            .separator()
            .item(&item("settings", "Settings…", Some("CmdOrCtrl+,"), true)?)
            .item(&PredefinedMenuItem::quit(app, Some("Exit"))?);
    }
    #[cfg(target_os = "macos")]
    {
        file = file.separator().item(&PredefinedMenuItem::close_window(app, None)?);
    }
    let file = file.build()?;

    let edit = SubmenuBuilder::new(app, "Edit")
        .item(&PredefinedMenuItem::undo(app, None)?)
        .item(&PredefinedMenuItem::redo(app, None)?)
        .separator()
        .item(&PredefinedMenuItem::cut(app, None)?)
        .item(&PredefinedMenuItem::copy(app, None)?)
        .item(&PredefinedMenuItem::paste(app, None)?)
        .item(&PredefinedMenuItem::select_all(app, None)?)
        .separator()
        .item(&item("copy-source", "Copy Source", None, state.has_part)?)
        .item(&item("point", "Point at a Place", Some("CmdOrCtrl+Shift+P"), state.has_part)?)
        .item(&item("clear-marks", "Clear Selection", None, state.has_part)?)
        .build()?;

    let views = [
        ("view-iso", "Isometric", "CmdOrCtrl+1"),
        ("view-top", "Top", "CmdOrCtrl+2"),
        ("view-front", "Front", "CmdOrCtrl+3"),
        ("view-right", "Right", "CmdOrCtrl+4"),
        ("view-back", "Back", "CmdOrCtrl+5"),
        ("view-left", "Left", "CmdOrCtrl+6"),
        ("view-bottom", "Bottom", "CmdOrCtrl+7"),
    ];
    let mut view = SubmenuBuilder::new(app, "View");
    for (id, text, accel) in views {
        view = view.item(&item(id, text, Some(accel), state.has_part)?);
    }
    let view = view
        .item(&item("fit", "Fit", Some("CmdOrCtrl+0"), true)?)
        .separator()
        .item(&check("print-layout", "Print Layout", None, !state.assembled, state.has_part)?)
        .item(&check("assembled", "Assembled", None, state.assembled, state.has_part)?)
        .separator()
        .item(&check("overhangs", "Overhangs", None, state.overhang, state.has_part)?)
        .item(&check("section", "Section", None, state.section, state.has_part)?)
        .item(&check("measure", "Measure", None, state.measure, state.has_part)?)
        .item(&check("point-tool", "Point", None, state.point, state.has_part)?)
        .item(&check("compare", "Compare", None, state.compare, state.has_part)?)
        .separator()
        .item(&item("toggle-panels", "Show or Hide Side Panels", None, true)?)
        .item(&PredefinedMenuItem::fullscreen(app, None)?)
        .build()?;

    let go = SubmenuBuilder::new(app, "Go")
        .item(&item("prev-version", "Previous Version", Some("CmdOrCtrl+["), state.has_part)?)
        .item(&item("next-version", "Next Version", Some("CmdOrCtrl+]"), state.has_part)?)
        .separator()
        .item(&item("prev-chat", "Previous Chat", None, true)?)
        .item(&item("next-chat", "Next Chat", None, true)?)
        .separator()
        .item(&item("focus-prompt", "Focus Prompt", Some("CmdOrCtrl+L"), true)?)
        .item(&item("stop", "Stop", Some("CmdOrCtrl+."), state.busy)?)
        .build()?;

    let window = SubmenuBuilder::new(app, "Window")
        .item(&PredefinedMenuItem::minimize(app, None)?)
        .item(&PredefinedMenuItem::maximize(app, Some("Zoom"))?)
        .separator()
        .item(&PredefinedMenuItem::bring_all_to_front(app, None)?)
        .build()?;

    #[allow(unused_mut)]
    let mut help = SubmenuBuilder::new(app, "Help")
        .item(&item("help", "Nozzle Help", None, true)?)
        .item(&item("shortcuts", "Keyboard Shortcuts", Some("CmdOrCtrl+/"), true)?)
        .separator()
        .item(&item("issue", "Report an Issue", None, true)?)
        .item(&item("releases", "Release Notes", None, true)?)
        .item(&item("github", "GitHub", None, true)?)
        .item(&item("license", "License", None, true)?);
    #[cfg(not(target_os = "macos"))]
    {
        help = help.separator().item(&item("about", "About Nozzle", None, true)?);
    }
    let help = help.build()?;

    let mut menu = MenuBuilder::new(app);
    #[cfg(target_os = "macos")]
    {
        let about = AboutMetadata {
            name: Some("Nozzle".into()),
            version: Some(env!("CARGO_PKG_VERSION").into()),
            copyright: Some("MIT".into()),
            ..Default::default()
        };
        let app_menu = SubmenuBuilder::new(app, "Nozzle")
            .item(&PredefinedMenuItem::about(app, Some("About Nozzle"), Some(about))?)
            .separator()
            .item(&item("settings", "Settings…", Some("CmdOrCtrl+,"), true)?)
            .separator()
            .item(&PredefinedMenuItem::services(app, None)?)
            .separator()
            .item(&PredefinedMenuItem::hide(app, None)?)
            .item(&PredefinedMenuItem::hide_others(app, None)?)
            .item(&PredefinedMenuItem::show_all(app, None)?)
            .separator()
            .item(&PredefinedMenuItem::quit(app, None)?)
            .build()?;
        menu = menu.item(&app_menu);
    }
    menu.item(&file)
        .item(&edit)
        .item(&view)
        .item(&go)
        .item(&window)
        .item(&help)
        .build()
}

fn link(id: &str) -> Option<&'static str> {
    Some(match id {
        "help" | "github" => GITHUB,
        "issue" => "https://github.com/Bujupah/nozzle/issues",
        "releases" => "https://github.com/Bujupah/nozzle/releases",
        "license" => "https://github.com/Bujupah/nozzle/blob/master/LICENSE",
        _ => return None,
    })
}

fn open_url(url: &str) -> std::io::Result<()> {
    #[cfg(target_os = "macos")]
    {
        Command::new("open").arg(url).status().map(|_| ())
    }
    #[cfg(windows)]
    {
        Command::new("cmd").args(["/C", "start", "", url]).status().map(|_| ())
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        Command::new("xdg-open").arg(url).status().map(|_| ())
    }
}
