mod xdg;

pub use xdg::XdgEnv;

#[cfg(not(target_os = "linux"))]
mod stub;

pub struct LinuxAdapter {
    env: Option<XdgEnv>,
    os_version: String,
}

impl Default for LinuxAdapter {
    fn default() -> Self {
        Self::new()
    }
}
