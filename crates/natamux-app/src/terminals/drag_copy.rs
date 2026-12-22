//! macOS hands a dragged screenshot thumbnail over as a file in a temporary folder, and deletes
//! that file soon after the drag: long before an agent reads a typed path. So a drop takes a
//! copy while the file is still there.

use std::ffi::OsStr;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use natamux_client::config::app_folder;
use natamux_core::workspaces::private_dir::{private_dir, private_file};
use natamux_proto::tasks::attachments::MAX_ATTACHMENT_SIZE;

/// The paths to type for files dropped on a terminal of `task_id`. The copies lie with the
/// task's files, so deleting the task removes them.
pub fn keep_dropped(paths: &[PathBuf], task_id: &str) -> Vec<PathBuf> {
    let Some(folder) = app_folder() else {
        return paths.to_vec();
    };
    let drops = folder.join("data/tasks").join(format!("{task_id}.drops"));
    paths.iter().map(|path| keep_path(path, &drops)).collect()
}

/// The bytes of a dragged temporary file. None for any other file.
pub fn drag_bytes(path: &Path) -> Option<Arc<[u8]>> {
    if !copyable(path) {
        return None;
    }
    fs::read(path).ok().map(Arc::from)
}

/// The drag's own folder (`NSIRD_…`) when `path` is in one, which macOS empties by itself.
fn drag_folder(path: &Path) -> Option<&OsStr> {
    let mut parts = path.components().map(Component::as_os_str);
    parts.find(|part| *part == "TemporaryItems")?;
    parts
        .next()
        .filter(|part| part.to_string_lossy().starts_with("NSIRD_"))
}

/// A file over the attachment limit keeps its own path: a long screen recording is not held.
fn copyable(path: &Path) -> bool {
    let small = |meta: fs::Metadata| meta.is_file() && meta.len() <= MAX_ATTACHMENT_SIZE;
    drag_folder(path).is_some() && fs::metadata(path).is_ok_and(small)
}

/// The copy of a dragged temporary file in `drops`. Any other file, and a copy that fails, keeps
/// its own path.
fn keep_path(path: &Path, drops: &Path) -> PathBuf {
    copy_into(path, drops).unwrap_or_else(|| path.to_path_buf())
}

fn copy_into(path: &Path, drops: &Path) -> Option<PathBuf> {
    if !copyable(path) {
        return None;
    }
    // The drag folder is new for each screenshot, so two files of one name never share a copy.
    let folder = drops.join(drag_folder(path)?);
    let copy = folder.join(path.file_name()?);
    private_dir(&folder).ok()?;
    fs::copy(path, &copy).ok()?;
    private_file(&copy).ok()?;
    Some(copy)
}

#[cfg(test)]
#[path = "drag_copy_tests.rs"]
mod tests;
