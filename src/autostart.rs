use crate::app_info;
use crate::win_util;
use serde::{Deserialize, Serialize};

const RUN_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum AutostartStatus {
    Disabled,
    RegistryUser(String),
    TaskSchedulerAdmin(String),
}

impl AutostartStatus {
    pub fn is_enabled(&self) -> bool {
        !matches!(self, AutostartStatus::Disabled)
    }

    pub fn label(&self) -> &'static str {
        match self {
            AutostartStatus::Disabled => "Nonaktif",
            AutostartStatus::RegistryUser(_) => "Aktif (Registry User)",
            AutostartStatus::TaskSchedulerAdmin(_) => "Aktif (Task Scheduler Admin)",
        }
    }

    pub fn detail(&self) -> Option<&str> {
        match self {
            AutostartStatus::Disabled => None,
            AutostartStatus::RegistryUser(cmd) | AutostartStatus::TaskSchedulerAdmin(cmd) => {
                Some(cmd.as_str())
            }
        }
    }
}

pub fn get_status() -> AutostartStatus {
    if let Ok(output) = win_util::hidden_command("schtasks")
        .args(["/Query", "/TN", app_info::AUTOSTART_NAME, "/FO", "LIST", "/V"])
        .output()
    {
        if output.status.success() {
            let text = String::from_utf8_lossy(&output.stdout);
            let task_cmd = text
                .lines()
                .find_map(|line| {
                    let trimmed = line.trim();
                    trimmed
                        .strip_prefix("Task To Run:")
                        .map(|rest| rest.trim().to_string())
                })
                .unwrap_or_else(|| "Task Scheduler (Highest)".to_string());
            return AutostartStatus::TaskSchedulerAdmin(task_cmd);
        }
    }

    if let Some(val) = win_util::reg_read_string(false, RUN_SUBKEY, app_info::AUTOSTART_NAME) {
        let trimmed = val.trim();
        if !trimmed.is_empty() {
            return AutostartStatus::RegistryUser(trimmed.to_string());
        }
    }

    AutostartStatus::Disabled
}

pub fn cleanup_legacy_entries() {
    for legacy in app_info::LEGACY_AUTOSTART_NAMES {
        let _ = win_util::reg_delete_hkcu_value(RUN_SUBKEY, legacy);
    }
}

pub fn set_enabled(enabled: bool, start_minimized: bool) -> Result<AutostartStatus, String> {
    cleanup_legacy_entries();

    if !enabled {
        let _ = delete_scheduled_task();
        win_util::reg_delete_hkcu_value(RUN_SUBKEY, app_info::AUTOSTART_NAME)?;
        return Ok(AutostartStatus::Disabled);
    }

    let exe = std::env::current_exe().map_err(|e| format!("Gagal membaca lokasi exe: {e}"))?;
    let exe_str = exe.to_string_lossy();
    let command = if start_minimized {
        format!("\"{exe_str}\" --minimized")
    } else {
        format!("\"{exe_str}\"")
    };

    if win_util::is_elevated() {
        let output = win_util::hidden_command("schtasks")
            .args([
                "/Create",
                "/TN",
                app_info::AUTOSTART_NAME,
                "/TR",
                &command,
                "/SC",
                "ONLOGON",
                "/RL",
                "HIGHEST",
                "/F",
            ])
            .output()
            .map_err(|e| format!("Gagal menjalankan schtasks: {e}"))?;

        if !output.status.success() {
            let err_msg = String::from_utf8_lossy(&output.stderr).trim().to_string();
            return Err(if err_msg.is_empty() {
                "Gagal membuat Task Scheduler autostart.".to_string()
            } else {
                format!("Gagal membuat Task Scheduler: {err_msg}")
            });
        }

        let _ = win_util::reg_delete_hkcu_value(RUN_SUBKEY, app_info::AUTOSTART_NAME);
        return Ok(AutostartStatus::TaskSchedulerAdmin(command));
    }

    let _ = delete_scheduled_task();
    win_util::reg_write_hkcu_string(RUN_SUBKEY, app_info::AUTOSTART_NAME, &command)?;
    Ok(AutostartStatus::RegistryUser(command))
}

fn delete_scheduled_task() -> Result<(), String> {
    let output = win_util::hidden_command("schtasks")
        .args(["/Delete", "/TN", app_info::AUTOSTART_NAME, "/F"])
        .output()
        .map_err(|e| format!("Gagal menjalankan schtasks delete: {e}"))?;
    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr);
        if !err.to_lowercase().contains("cannot find") {
            return Err(err.trim().to_string());
        }
    }
    Ok(())
}
