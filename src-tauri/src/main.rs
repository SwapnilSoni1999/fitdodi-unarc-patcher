#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod archives;
mod inno_patch;
mod patch;
use patch::{Answer, FileInfo};
use std::path::PathBuf;

struct System {
    cpus: usize,
    workers: usize,
}

#[tauri::command]
fn machine(config: tauri::State<System>) -> (usize, usize) {
    (config.cpus, config.workers)
}

#[tauri::command]
async fn choose(window: tauri::WebviewWindow) -> Answer<Option<PathBuf>> {
    tauri::async_runtime::spawn_blocking(move || {
        rfd::FileDialog::new()
            .set_parent(&window)
            .set_title("Select the original Setup.exe")
            .add_filter("Windows installer", &["exe"])
            .pick_file()
    })
    .await
    .map_err(|_| "Could not open the file picker.".into())
}

#[tauri::command]
async fn inspect(path: PathBuf, config: tauri::State<'_, System>) -> Answer<FileInfo> {
    let n = config.workers;
    tauri::async_runtime::spawn_blocking(move || patch::process(path, n, None))
        .await
        .map_err(|_| "Failed to verify the installer.")?
}

#[tauri::command]
async fn create_copy(
    path: PathBuf,
    source_hash: String,
    config: tauri::State<'_, System>,
) -> Answer<FileInfo> {
    let n = config.workers;
    tauri::async_runtime::spawn_blocking(move || patch::process(path, n, Some(source_hash)))
        .await
        .map_err(|_| "Could not complete the copy.")?
}

#[tauri::command]
async fn show_copy(path: PathBuf, config: tauri::State<'_, System>) -> Answer<()> {
    let info = inspect(path, config).await?;
    if !info.ready {
        return Err("Could not find the verified output.".into());
    }
    let explorer =
        PathBuf::from(std::env::var_os("SystemRoot").ok_or("Windows folder not found.")?)
            .join("explorer.exe");
    std::process::Command::new(explorer)
        .arg("/select,")
        .arg(info.output)
        .spawn()
        .map(|_| ())
        .map_err(|_| "Could not open File Explorer.".into())
}

fn main() {
    let cpus = patch::cpu_count();
    tauri::Builder::default()
        .manage(archives::Scan::default())
        .manage(System {
            cpus,
            workers: patch::workers(cpus),
        })
        .invoke_handler(tauri::generate_handler![
            machine,
            choose,
            inspect,
            create_copy,
            show_copy,
            archives::check_archives,
            archives::stop_scan
        ])
        .run(tauri::generate_context!())
        .expect("Could not start AFR Patcher");
}
