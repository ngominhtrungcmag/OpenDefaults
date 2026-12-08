use crate::LinuxAdapter;

impl LinuxAdapter {
    pub fn new() -> Self {
        Self {
            env: None,
            os_version: "unknown".into(),
        }
    }
}
