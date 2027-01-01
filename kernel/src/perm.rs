// Who may touch which path. Pure, so it can be tested on the host.

/// `path` must already be resolved (no ".", ".." or leading slash).
pub fn may(user: &str, admin: bool, path: &str, write: bool) -> bool {
    // Password hashes and the audit log are only ever handled by the kernel.
    if path == "system/users" || path == "system/audit" { return false; }
    if admin { return true; }
    let mut parts = path.split('/');
    match parts.next() {
        Some("system") => false,
        Some("home") => match parts.next() { Some(owner) if !owner.is_empty() => owner == user, _ => !write },
        Some("apps") => !write,
        _ => true,
    }
}
