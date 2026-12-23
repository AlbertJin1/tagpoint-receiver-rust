//! Talking to the Service Control Manager about TagPointService.

use std::ffi::{OsStr, OsString};
use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use serde::Serialize;
use windows_service::service::{
    Service, ServiceAccess, ServiceAction, ServiceActionType, ServiceErrorControl,
    ServiceFailureActions, ServiceFailureResetPeriod, ServiceInfo, ServiceStartType, ServiceState,
    ServiceType,
};
use windows_service::service_manager::{ServiceManager, ServiceManagerAccess};

use crate::SERVICE_NAME;

const NOT_INSTALLED: i32 = 1060;
const ALREADY_RUNNING: i32 = 1056;
const NOT_RUNNING: i32 = 1062;
const TIMEOUT: Duration = Duration::from_secs(25);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    NotInstalled,
    Running,
    Stopped,
    Starting,
    Stopping,
    Unknown,
}

fn os_code(e: &windows_service::Error) -> Option<i32> {
    match e {
        windows_service::Error::Winapi(e) => e.raw_os_error(),
        _ => None,
    }
}

/// None if the service isn't installed.
fn open(access: ServiceAccess) -> Result<Option<Service>> {
    let manager = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT)?;
    match manager.open_service(SERVICE_NAME, access) {
        Ok(service) => Ok(Some(service)),
        Err(e) if os_code(&e) == Some(NOT_INSTALLED) => Ok(None),
        Err(e) => Err(e).context("Couldn't open the TagPoint service"),
    }
}

/// Works for standard users too.
pub fn status() -> Status {
    let service = match open(ServiceAccess::QUERY_STATUS) {
        Ok(Some(service)) => service,
        Ok(None) => return Status::NotInstalled,
        Err(_) => return Status::Unknown,
    };
    match service.query_status().map(|s| s.current_state) {
        Ok(ServiceState::Running) => Status::Running,
        Ok(ServiceState::Stopped) => Status::Stopped,
        Ok(ServiceState::StartPending) => Status::Starting,
        Ok(ServiceState::StopPending) => Status::Stopping,
        _ => Status::Unknown,
    }
}

fn wait_for(service: &Service, wanted: ServiceState) -> Result<()> {
    let deadline = Instant::now() + TIMEOUT;
    loop {
        let state = service.query_status()?.current_state;
        if state == wanted {
            return Ok(());
        }
        if wanted == ServiceState::Running && state == ServiceState::Stopped {
            bail!("The service started but stopped again right away. The Activity page shows why.");
        }
        if Instant::now() > deadline {
            bail!("The service is taking too long to respond.");
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

pub fn start() -> Result<()> {
    let service = open(ServiceAccess::QUERY_STATUS | ServiceAccess::START)?
        .context("The TagPoint service isn't installed.")?;
    match service.start(&[] as &[&OsStr]) {
        Err(e) if os_code(&e) != Some(ALREADY_RUNNING) => {
            return Err(e).context("Windows couldn't start the service");
        }
        _ => {}
    }
    wait_for(&service, ServiceState::Running)
}

/// Fine if it's already stopped or not installed.
pub fn stop() -> Result<()> {
    let Some(service) = open(ServiceAccess::QUERY_STATUS | ServiceAccess::STOP)? else {
        return Ok(());
    };
    match service.stop() {
        Err(e) if os_code(&e) != Some(NOT_RUNNING) => {
            return Err(e).context("Windows couldn't stop the service");
        }
        _ => {}
    }
    wait_for(&service, ServiceState::Stopped)
}

/// Registers the service, or repoints an existing registration (such as the
/// C# version's) at this exe.
pub fn install(exe: &Path) -> Result<()> {
    let info = ServiceInfo {
        name: SERVICE_NAME.into(),
        display_name: "TagPoint Service".into(),
        service_type: ServiceType::OWN_PROCESS,
        start_type: ServiceStartType::AutoStart,
        error_control: ServiceErrorControl::Normal,
        executable_path: exe.into(),
        launch_arguments: vec![OsString::from("--service")],
        dependencies: vec![],
        account_name: None,
        account_password: None,
    };
    let access =
        ServiceAccess::QUERY_STATUS | ServiceAccess::CHANGE_CONFIG | ServiceAccess::START;
    let service = match open(access)? {
        Some(service) => {
            service.change_config(&info)?;
            service
        }
        None => ServiceManager::local_computer(
            None::<&str>,
            ServiceManagerAccess::CONNECT | ServiceManagerAccess::CREATE_SERVICE,
        )?
        .create_service(&info, access)
        .context("Windows refused to register the service")?,
    };

    service.set_description("Receives CSV/TXT inventory exports from the TagPoint app over the LAN.")?;
    let retry = ServiceAction {
        action_type: ServiceActionType::Restart,
        delay: Duration::from_secs(5),
    };
    service.update_failure_actions(ServiceFailureActions {
        reset_period: ServiceFailureResetPeriod::After(Duration::from_secs(86400)),
        reboot_msg: None,
        command: None,
        actions: Some(vec![retry.clone(), retry.clone(), retry]),
    })?;
    service.set_failure_actions_on_non_crash_failures(true)?;
    Ok(())
}

pub fn uninstall() -> Result<()> {
    stop()?;
    if let Some(service) = open(ServiceAccess::DELETE)? {
        service.delete().context("Windows refused to remove the service")?;
    }
    Ok(())
}
