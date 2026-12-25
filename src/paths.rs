use std::path::{Path, PathBuf};

pub fn project_root() -> PathBuf {
    if let Ok(cwd) = std::env::current_dir() {
        if cwd.join("samples").is_dir() {
            return cwd;
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            if dir.join("samples").is_dir() {
                return dir.to_path_buf();
            }
            if let Some(parent) = dir.parent() {
                if parent.join("samples").is_dir() {
                    return parent.to_path_buf();
                }
            }
        }
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

pub fn sample_path(root: &Path, name: &str) -> PathBuf {
    root.join("samples").join(name)
}

pub fn rec_model_path(root: &Path) -> PathBuf {
    root.join("models").join("PP-OCRv6_rec_small.onnx")
}

pub fn rec_dict_path(root: &Path) -> PathBuf {
    root.join("assets").join("ppocrv6_dict.txt")
}
