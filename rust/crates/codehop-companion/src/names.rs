//! Names that setup, doctor and autostart must agree on, plus the pre-rename ones they still recognise.

pub const APP_NAME: &str = "Codehop";
/// Keep in step with `$taskName` in autostart.ps1.
pub const TASK_NAME: &str = "Codehop";
pub const LEGACY_TASK_NAME: &str = "Code Autofill";
pub const FIREWALL_RULE: &str = "Codehop companion";
pub const LEGACY_FIREWALL_RULE: &str = "Code Autofill";

/// A Microsoft Entra application (client) ID: a GUID in its 8-4-4-4-12 form.
pub fn is_client_id(id: &str) -> bool {
    let groups: Vec<&str> = id.split('-').collect();
    groups.len() == 5
        && groups
            .iter()
            .zip([8, 4, 4, 4, 12])
            .all(|(g, n)| g.len() == n && g.bytes().all(|b| b.is_ascii_hexdigit()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_ids() {
        assert!(is_client_id("0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0"));
        assert!(is_client_id("0F1E2D3C-4B5A-6978-8796-A5B4C3D2E1F0"));
        assert!(!is_client_id("nope"));
        assert!(!is_client_id(""));
        assert!(!is_client_id("0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f"));
        assert!(!is_client_id("0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1fg"));
        assert!(!is_client_id(" 0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0"));
    }
}
