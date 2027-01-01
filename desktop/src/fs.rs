//! The NovaOS home folder. File apps only open paths inside it.
use std::path::{Component, Path, PathBuf};

pub fn home() -> PathBuf {
    let base = std::env::var_os("NOVA_HOME").map(PathBuf::from).unwrap_or_else(|| {
        let user = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"));
        user.map(PathBuf::from).unwrap_or_else(|| ".".into()).join("NovaOS")
    });
    let _ = std::fs::create_dir_all(&base);
    base
}

/// Joins a relative name onto `root`, refusing anything that could leave it.
pub fn safe_join(root: &Path, name: &str) -> Result<PathBuf, String> {
    let rel = Path::new(name);
    if name.is_empty() || !rel.components().all(|c| matches!(c, Component::Normal(_))) {
        return Err(format!("'{name}' is not a plain path inside the home folder"));
    }
    let path = root.join(rel);
    // Resolve symlinks of the nearest existing ancestor so a link cannot escape.
    let real_root = root.canonicalize().map_err(|e| e.to_string())?;
    let mut probe = path.as_path();
    while !probe.exists() && probe.symlink_metadata().is_err() {
        probe = probe.parent().ok_or("bad path")?;
    }
    let real = probe.canonicalize().map_err(|e| e.to_string())?;
    if !real.starts_with(&real_root) {
        return Err("path leaves the home folder".into());
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_escapes() {
        let root = std::env::temp_dir();
        assert!(safe_join(&root, "notes.txt").is_ok());
        assert!(safe_join(&root, "../secret").is_err());
        assert!(safe_join(&root, "/etc/passwd").is_err());
        assert!(safe_join(&root, "").is_err());
    }
}
