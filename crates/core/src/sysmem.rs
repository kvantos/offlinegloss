//! Available/total memory, CPU cores and the device class (specs/002-local-llm research R4,
//! R5). Uses `sysinfo`: `MemAvailable` on Linux/Android, free + inactive + purgeable on macOS.

use serde::{Deserialize, Serialize};

/// Testing hook: replaces the measured available memory (bytes). Only honoured in builds
/// with the `test-util` feature (the CLI's `dev-fixtures`), never in release builds.
pub const ENV_DEBUG_AVAILABLE_MEM: &str = "OFFLINEGLOSS_DEBUG_AVAILABLE_MEM";

/// Testing hook: replaces the installed (total) memory in bytes, for size tiers and
/// suitability (specs/007-model-choices research R3). `test-util` builds only.
pub const ENV_DEBUG_TOTAL_MEM: &str = "OFFLINEGLOSS_DEBUG_TOTAL_MEM";

/// Testing hook: `cpu` or `apple` replaces the detected machine class (speed figures).
/// `test-util` builds only.
pub const ENV_DEBUG_MACHINE_CLASS: &str = "OFFLINEGLOSS_DEBUG_MACHINE_CLASS";

/// More threads than this do not speed up memory-bound generation (R5).
pub const MAX_DEFAULT_THREADS: u32 = 8;

/// Desktop or phone: decides recommendations (FR-003), context and chunk sizes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DeviceClass {
    Desktop,
    Phone,
}

impl DeviceClass {
    pub fn current() -> Self {
        if cfg!(target_os = "android") {
            DeviceClass::Phone
        } else {
            DeviceClass::Desktop
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            DeviceClass::Desktop => "desktop",
            DeviceClass::Phone => "phone",
        }
    }

    /// Default context length in tokens (R5).
    pub fn default_context(self) -> u32 {
        match self {
            DeviceClass::Desktop => 4096,
            DeviceClass::Phone => 2048,
        }
    }

    /// Maximum input tokens of one translation part (R12).
    pub fn max_part_tokens(self) -> usize {
        match self {
            DeviceClass::Desktop => 1000,
            DeviceClass::Phone => 600,
        }
    }
}

fn system_with_memory() -> Option<sysinfo::System> {
    let mut sys = sysinfo::System::new().ok()?;
    sys.refresh_memory();
    Some(sys)
}

/// Memory available to a new allocation now, in bytes; 0 if it cannot be read.
pub fn available_memory() -> u64 {
    #[cfg(feature = "test-util")]
    if let Some(v) = std::env::var(ENV_DEBUG_AVAILABLE_MEM)
        .ok()
        .and_then(|v| v.trim().parse().ok())
    {
        return v;
    }
    system_with_memory().map_or(0, |s| s.available_memory())
}

/// Installed memory in bytes; 0 if it cannot be read.
pub fn total_memory() -> u64 {
    #[cfg(feature = "test-util")]
    if let Some(v) = std::env::var(ENV_DEBUG_TOTAL_MEM)
        .ok()
        .and_then(|v| v.trim().parse().ok())
    {
        return v;
    }
    system_with_memory().map_or(0, |s| s.total_memory())
}

/// Reference machine class for speed figures (specs/007-model-choices research R4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MachineClass {
    /// CPU-only inference (the 4-core reference laptop).
    Cpu,
    /// Apple Silicon (Metal).
    Apple,
}

impl MachineClass {
    /// `Apple` on macOS/aarch64, otherwise `Cpu`.
    pub fn current() -> Self {
        if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
            MachineClass::Apple
        } else {
            MachineClass::Cpu
        }
    }
}

/// [`MachineClass::current`], or the [`ENV_DEBUG_MACHINE_CLASS`] override in test builds.
pub fn machine_class() -> MachineClass {
    #[cfg(feature = "test-util")]
    match std::env::var(ENV_DEBUG_MACHINE_CLASS).as_deref() {
        Ok("apple") => return MachineClass::Apple,
        Ok("cpu") => return MachineClass::Cpu,
        _ => {}
    }
    MachineClass::current()
}

/// Physical CPU cores (hyper-threads not counted); at least 1.
pub fn physical_cores() -> u32 {
    sysinfo::System::physical_core_count()
        .ok()
        .or_else(|| std::thread::available_parallelism().ok().map(|n| n.get()))
        .unwrap_or(1)
        .max(1) as u32
}

/// Threads for inference: the configured value, or physical cores capped at 8 (R5).
pub fn threads(configured: u32) -> u32 {
    if configured > 0 {
        configured
    } else {
        physical_cores().min(MAX_DEFAULT_THREADS)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_something_plausible() {
        assert!(total_memory() > 0);
        assert!(physical_cores() >= 1);
        assert!(threads(0) >= 1 && threads(0) <= MAX_DEFAULT_THREADS);
        assert_eq!(threads(3), 3);
    }

    #[test]
    fn device_class_defaults() {
        assert_eq!(DeviceClass::Desktop.default_context(), 4096);
        assert_eq!(DeviceClass::Phone.default_context(), 2048);
        assert_eq!(DeviceClass::Phone.max_part_tokens(), 600);
        #[cfg(not(target_os = "android"))]
        assert_eq!(DeviceClass::current(), DeviceClass::Desktop);
    }

    #[test]
    fn machine_class_matches_the_target() {
        if std::env::var_os(ENV_DEBUG_MACHINE_CLASS).is_some() {
            return;
        }
        let expected = if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
            MachineClass::Apple
        } else {
            MachineClass::Cpu
        };
        assert_eq!(machine_class(), expected);
    }
}
