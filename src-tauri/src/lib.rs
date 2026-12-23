//! Vỏ mỏng: nhận lệnh từ giao diện, gọi engine, mỗi lúc chỉ một đợt chép.

use engine::{job, message, types::*, win};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
};
use tauri::{Manager, State, async_runtime::spawn_blocking, ipc::Channel, webview::PageLoadEvent};

#[derive(Default)]
struct Job(Mutex<Option<Arc<AtomicBool>>>);

impl Job {
    fn begin(&self) -> Result<Arc<AtomicBool>, String> {
        let mut running = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if running.is_some() {
            return Err("Đang chép, hãy đợi hoặc bấm Huỷ.".into());
        }
        Ok(running.insert(Arc::default()).clone())
    }

    fn cancel(&self) {
        if let Some(flag) = &*self.0.lock().unwrap_or_else(PoisonError::into_inner) {
            flag.store(true, Ordering::Relaxed);
        }
    }

    fn end(&self) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct PathInfo {
    path: String,
    is_dir: bool,
    disk: DiskInfo,
}

const CRASHED: &str = "App gặp lỗi bất ngờ. Dữ liệu nguồn không bị đụng tới, hãy thử chạy lại.";

fn paths(list: Vec<String>) -> Vec<PathBuf> {
    list.into_iter().map(PathBuf::from).collect()
}

#[tauri::command]
async fn path_info(path: String) -> Result<PathInfo, String> {
    spawn_blocking(move || {
        let p = win::verbatim(Path::new(&path)).map_err(|e| message(&e))?;
        let is_dir = std::fs::metadata(&p).map_err(|e| message(&e))?.is_dir();
        let disk = win::disk_info(&p).map_err(|e| message(&e))?;
        Ok(PathInfo { is_dir, disk, path })
    })
    .await
    .map_err(|_| CRASHED.to_string())?
}

#[tauri::command]
async fn prepare(sources: Vec<String>, dest: String) -> Result<Preview, String> {
    spawn_blocking(move || job::prepare(&paths(sources), Path::new(&dest)))
        .await
        .map_err(|_| CRASHED.to_string())
}

#[tauri::command]
async fn start(
    sources: Vec<String>,
    dest: String,
    options: Options,
    on_progress: Channel<Progress>,
    state: State<'_, Job>,
) -> Result<Report, String> {
    let cancel = state.begin()?;
    let result = spawn_blocking(move || {
        job::run(&paths(sources), Path::new(&dest), &options, &cancel, &|p| {
            let _ = on_progress.send(p);
        })
    })
    .await;
    // Engine có panic thì `result` là Err, vẫn tới được dòng này.
    state.end();
    result.map_err(|_| CRASHED.to_string())
}

#[tauri::command]
fn cancel(state: State<'_, Job>) {
    state.cancel();
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(Job::default())
        // Trang bị tải lại thì giao diện không còn biết đợt đang chép, nên phải dừng đợt đó.
        .on_page_load(|webview, load| {
            if load.event() == PageLoadEvent::Started {
                webview.state::<Job>().cancel();
            }
        })
        .invoke_handler(tauri::generate_handler![path_info, prepare, start, cancel])
        .run(tauri::generate_context!())
        .expect("không mở được cửa sổ");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn second_begin_is_rejected() {
        let job = Job::default();
        job.begin().unwrap();
        assert_eq!(job.begin().unwrap_err(), "Đang chép, hãy đợi hoặc bấm Huỷ.");
        job.end();
        assert!(job.begin().is_ok());
    }
}
