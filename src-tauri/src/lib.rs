use std::io;
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use nozzle_harness::acp::Models;
use nozzle_harness::agents::{self, AgentInfo};
use nozzle_harness::clients::{self, CheckedClient, Client, ClientDraft};
use nozzle_harness::connections::{self, ConnectionDraft, ConnectionInfo, Preset};
use nozzle_harness::artifacts::write_mesh;
use nozzle_harness::events::{HarnessEvent, JobRequest};
use nozzle_harness::mesh::{MeshBuffers, TriMesh};
use nozzle_harness::models::Library;
use nozzle_harness::pipeline::run_job;
use nozzle_harness::stop::Stop;
use serde::Deserialize;
use tauri::ipc::{Channel, InvokeBody, Request};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;

mod menu;

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum ExportFormat {
    #[serde(rename = "3mf")]
    ThreeMf,
    Stl,
}

impl ExportFormat {
    fn extension(self) -> &'static str {
        match self {
            Self::ThreeMf => "3mf",
            Self::Stl => "stl",
        }
    }
}

/// The switch that ends the job in progress. The window runs one job at a time.
#[derive(Default)]
struct Running(Mutex<Stop>);

/// Runs one job and streams its events to the window while it works.
#[tauri::command]
async fn run_harness(
    app: AppHandle,
    running: State<'_, Running>,
    request: JobRequest,
    on_event: Channel<HarnessEvent>,
) -> Result<(), String> {
    let data_dir = data_dir(&app)?;
    let stop = Stop::default();
    *running.0.lock().map_err(|e| e.to_string())? = stop.clone();
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or_default();
    let request = JobRequest {
        out_dir: data_dir
            .join("parts")
            .join(stamp.to_string())
            .to_string_lossy()
            .into_owned(),
        data_dir: data_dir.to_string_lossy().into_owned(),
        ..request
    };
    tauri::async_runtime::spawn_blocking(move || {
        run_job(request, &stop, |event| {
            let _ = on_event.send(event);
        });
    })
    .await
    .map_err(|e| format!("The build stopped unexpectedly: {e}"))
}

#[tauri::command]
fn stop_harness(running: State<'_, Running>) -> Result<(), String> {
    running.0.lock().map_err(|e| e.to_string())?.set();
    Ok(())
}

#[tauri::command]
async fn list_agents(app: AppHandle) -> Result<Vec<AgentInfo>, String> {
    let dir = data_dir(&app)?;
    off_main(move || Ok(agents::installed(&dir))).await
}

#[tauri::command]
async fn agent_models(app: AppHandle, id: String) -> Result<Models, String> {
    let dir = data_dir(&app)?;
    off_main(move || agents::models(&id, &dir).map_err(|e| e.to_string())).await
}

#[tauri::command]
async fn set_up_agent(app: AppHandle, id: String) -> Result<(), String> {
    let dir = data_dir(&app)?;
    off_main(move || agents::install_adapter(&id, &dir)).await
}

#[tauri::command]
fn list_presets() -> Vec<Preset> {
    connections::PRESETS.to_vec()
}

#[tauri::command]
async fn list_connections(app: AppHandle) -> Result<Vec<ConnectionInfo>, String> {
    let dir = data_dir(&app)?;
    off_main(move || Ok(connections::list(&dir))).await
}

#[tauri::command]
async fn save_connection(app: AppHandle, draft: ConnectionDraft) -> Result<ConnectionInfo, String> {
    let dir = data_dir(&app)?;
    off_main(move || connections::put(&dir, draft)).await
}

#[tauri::command]
async fn forget_connection(app: AppHandle, id: String) -> Result<(), String> {
    let dir = data_dir(&app)?;
    off_main(move || connections::remove(&dir, &id)).await
}

#[tauri::command]
async fn list_clients(app: AppHandle) -> Result<Vec<Client>, String> {
    let dir = data_dir(&app)?;
    off_main(move || Ok(clients::list(&dir))).await
}

#[tauri::command]
async fn save_client(app: AppHandle, draft: ClientDraft) -> Result<CheckedClient, String> {
    let dir = data_dir(&app)?;
    off_main(move || clients::add(&dir, draft)).await
}

#[tauri::command]
async fn forget_client(app: AppHandle, id: String) -> Result<(), String> {
    let dir = data_dir(&app)?;
    off_main(move || clients::remove(&dir, &id)).await
}

#[tauri::command]
async fn model_checks(app: AppHandle) -> Result<u32, String> {
    let dir = data_dir(&app)?;
    off_main(move || Ok(connections::load(&dir).checks)).await
}

#[tauri::command]
async fn set_model_checks(app: AppHandle, checks: u32) -> Result<u32, String> {
    let dir = data_dir(&app)?;
    off_main(move || connections::set_checks(&dir, checks).map(|s| s.checks)).await
}

/// Keeps a copy of a model file so that parts can import it, and returns its name.
#[tauri::command]
async fn keep_model(app: AppHandle, request: Request<'_>) -> Result<String, String> {
    let name = request.headers().get("file-name").and_then(|n| n.to_str().ok());
    let name = name.and_then(percent_decoded).ok_or("The file has no name.")?;
    let InvokeBody::Raw(bytes) = request.body() else {
        return Err("The file did not arrive.".into());
    };
    let (bytes, dir) = (bytes.clone(), data_dir(&app)?);
    off_main(move || Library::new(&dir).add(&name, &bytes)).await
}

/// Headers only carry plain characters, so the window encodes the file name.
fn percent_decoded(text: &str) -> Option<String> {
    let mut out = Vec::new();
    let mut bytes = text.bytes();
    while let Some(byte) = bytes.next() {
        if byte != b'%' {
            out.push(byte);
            continue;
        }
        let digit = |b: Option<u8>| char::from(b?).to_digit(16);
        let (high, low) = (digit(bytes.next())?, digit(bytes.next())?);
        out.push((high * 16 + low) as u8);
    }
    String::from_utf8(out).ok()
}

fn data_dir(app: &AppHandle) -> Result<PathBuf, String> {
    app.path().app_data_dir().map_err(|e| e.to_string())
}

async fn off_main<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(work).await.map_err(|e| e.to_string())?
}

/// Asks where to save the OpenSCAD source of the part.
#[tauri::command]
async fn export_source(app: AppHandle, source: String, name: String) -> Result<Option<String>, String> {
    let picked = tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .add_filter("OpenSCAD", &["scad"])
            .set_file_name(format!("{name}.scad"))
            .blocking_save_file()
    })
    .await
    .map_err(|e| e.to_string())?;
    let Some(picked) = picked else {
        return Ok(None);
    };
    let path = with_extension(picked.into_path().map_err(|e| e.to_string())?, "scad");
    std::fs::write(&path, source).map_err(|e| format!("Could not save {}: {e}", path.display()))?;
    Ok(Some(path.to_string_lossy().into_owned()))
}

/// Asks where to save the part. Returns the path, or `None` when the user cancels.
#[tauri::command]
async fn export_mesh(
    app: AppHandle,
    mesh: MeshBuffers,
    format: ExportFormat,
    name: String,
) -> Result<Option<String>, String> {
    let mesh = TriMesh::from_buffers(&mesh)?;
    let extension = format.extension();
    let picked = tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .add_filter(extension.to_uppercase(), &[extension])
            .set_file_name(format!("{name}.{extension}"))
            .blocking_save_file()
    })
    .await
    .map_err(|e| e.to_string())?;
    let Some(picked) = picked else {
        return Ok(None);
    };
    let path = with_extension(picked.into_path().map_err(|e| e.to_string())?, extension);
    write_mesh(&path, &mesh).map_err(|e| format!("Could not save {}: {e}", path.display()))?;
    Ok(Some(path.to_string_lossy().into_owned()))
}

fn with_extension(path: PathBuf, extension: &str) -> PathBuf {
    let matches = path
        .extension()
        .is_some_and(|found| found.eq_ignore_ascii_case(extension));
    if matches {
        return path;
    }
    let mut name = path.into_os_string();
    name.push(".");
    name.push(extension);
    PathBuf::from(name)
}

#[tauri::command]
fn reveal_path(path: String) -> Result<(), String> {
    let target = Path::new(&path);
    if !target.exists() {
        return Err(format!("{path} no longer exists."));
    }
    show_in_folder(target).map_err(|e| e.to_string())
}

#[cfg(target_os = "macos")]
fn show_in_folder(target: &Path) -> io::Result<()> {
    Command::new("open").arg("-R").arg(target).status().map(|_| ())
}

/// Explorer reads its options in its own way: the quotes may only go around the path.
#[cfg(windows)]
fn show_in_folder(target: &Path) -> io::Result<()> {
    let option = format!("/select,\"{}\"", target.display());
    Command::new("explorer").raw_arg(option).spawn().map(|_| ())
}

#[cfg(not(any(target_os = "macos", windows)))]
fn show_in_folder(target: &Path) -> io::Result<()> {
    Command::new("xdg-open").arg(target.parent().unwrap_or(target)).status().map(|_| ())
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(Running::default())
        .invoke_handler(tauri::generate_handler![
            run_harness,
            stop_harness,
            list_agents,
            agent_models,
            set_up_agent,
            list_presets,
            list_connections,
            save_connection,
            forget_connection,
            list_clients,
            save_client,
            forget_client,
            model_checks,
            set_model_checks,
            export_mesh,
            export_source,
            keep_model,
            reveal_path,
            menu::set_menu_state
        ])
        .setup(|app| {
            menu::install(app.handle())?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running Nozzle");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_extension_is_added() {
        let fix = |p: &str| with_extension(PathBuf::from(p), "3mf");
        assert_eq!(fix("/a/part.3mf"), PathBuf::from("/a/part.3mf"));
        assert_eq!(fix("/a/part.3MF"), PathBuf::from("/a/part.3MF"));
        assert_eq!(fix("/a/part"), PathBuf::from("/a/part.3mf"));
        assert_eq!(fix("/a/part v1.2"), PathBuf::from("/a/part v1.2.3mf"));
    }

    #[test]
    fn encoded_file_names_are_read() {
        assert_eq!(percent_decoded("a%20b.3mf").as_deref(), Some("a b.3mf"));
        assert_eq!(percent_decoded("%C3%A9.stl").as_deref(), Some("é.stl"));
        assert_eq!(percent_decoded("50%"), None);
    }
}
