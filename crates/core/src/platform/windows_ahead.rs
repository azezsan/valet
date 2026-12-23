//! What the recorder process asks Windows for so that a game which takes
//! the whole PC does not hold it up. OBS Studio's window asks for its own
//! process before it starts the engine; a program that starts the engine
//! alone has to ask itself. What each call does, and what is not known of
//! it, is in `docs/apis/libobs.md` under "Keeping up beside a game".
//!
//! Every call may be refused, and a refusal changes nothing else: the
//! recorder then records as it would have without asking.

use std::ffi::c_void;

use windows::Wdk::Graphics::Direct3D::{
    D3DKMT_SCHEDULINGPRIORITYCLASS, D3DKMT_SCHEDULINGPRIORITYCLASS_ABOVE_NORMAL,
    D3DKMTGetProcessSchedulingPriorityClass, D3DKMTSetProcessSchedulingPriorityClass,
};
use windows::Win32::Foundation::{CloseHandle, ERROR_NOT_ALL_ASSIGNED, GetLastError, HANDLE, LUID};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::Security::{
    AdjustTokenPrivileges, LUID_AND_ATTRIBUTES, LookupPrivilegeValueW, SE_INC_BASE_PRIORITY_NAME,
    SE_PRIVILEGE_ENABLED, TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES, TOKEN_QUERY,
};
use windows::Win32::System::Threading::{
    ABOVE_NORMAL_PRIORITY_CLASS, GetCurrentProcess, NORMAL_PRIORITY_CLASS, OpenProcessToken,
    PROCESS_POWER_THROTTLING_CURRENT_VERSION, PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
    PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION, PROCESS_POWER_THROTTLING_STATE,
    ProcessPowerThrottling, SetPriorityClass, SetProcessInformation,
};
use windows::core::{IUnknown, Interface};

/// The highest of the priorities a device's work can have beside that of
/// other programs of its class; 0 is what every device starts with.
const FIRST_OF_ITS_CLASS: i32 = 7;

pub fn ask() -> Vec<String> {
    let said = |what: &str, outcome: Result<(), String>| match outcome {
        Ok(()) => format!("{what}: yes"),
        Err(why) => format!("{what}: no ({why})"),
    };
    vec![
        said(
            "Windows lets the recorder raise its graphics priority",
            allow_raising(),
        ),
        said(
            "Windows leaves the recorder at full speed with its timer exact",
            full_speed().map_err(|e| e.to_string()),
        ),
        said(
            "the graphics card takes the recorder's work before other programs'",
            graphics_class(D3DKMT_SCHEDULINGPRIORITYCLASS_ABOVE_NORMAL),
        ),
    ]
}

/// Switches on the privilege OBS's engine needs when it asks for the
/// graphics card's highest class. Only an administrator's process has it.
fn allow_raising() -> Result<(), String> {
    // SAFETY: the token is this call's own and closed below; every pointer
    // is to a local that outlives its call.
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(
            GetCurrentProcess(),
            TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY,
            &mut token,
        )
        .map_err(|e| e.to_string())?;
        let enabled = enable(token);
        let _ = CloseHandle(token);
        enabled
    }
}

/// # Safety
/// `token` is open for adjusting its privileges.
unsafe fn enable(token: HANDLE) -> Result<(), String> {
    // SAFETY: as the caller promises, and as in `allow_raising`.
    unsafe {
        let mut privilege = LUID::default();
        LookupPrivilegeValueW(None, SE_INC_BASE_PRIORITY_NAME, &mut privilege)
            .map_err(|e| e.to_string())?;
        let wanted = TOKEN_PRIVILEGES {
            PrivilegeCount: 1,
            Privileges: [LUID_AND_ATTRIBUTES {
                Luid: privilege,
                Attributes: SE_PRIVILEGE_ENABLED,
            }],
        };
        AdjustTokenPrivileges(token, false, Some(&wanted), 0, None, None)
            .map_err(|e| e.to_string())?;
        // It succeeds without the privilege too, and only says so here.
        match GetLastError() == ERROR_NOT_ALL_ASSIGNED {
            true => Err("Valet does not run as administrator".into()),
            false => Ok(()),
        }
    }
}

/// Keeps Windows from taking a process without a window for background work:
/// slower cores to save power, and a timer that wakes it late.
fn full_speed() -> windows::core::Result<()> {
    let state = PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED
            | PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION,
        // Neither: this is what switches both off for good.
        StateMask: 0,
    };
    // SAFETY: `state` is of the class named and outlives the call.
    unsafe {
        SetProcessInformation(
            GetCurrentProcess(),
            ProcessPowerThrottling,
            (&raw const state).cast(),
            size_of_val(&state) as u32,
        )
    }
}

fn graphics_class(class: D3DKMT_SCHEDULINGPRIORITYCLASS) -> Result<(), String> {
    // SAFETY: the pseudo handle of this process is always valid.
    let status = unsafe { D3DKMTSetProcessSchedulingPriorityClass(GetCurrentProcess(), class) };
    match status.is_ok() {
        true => Ok(()),
        false => Err(format!("{:#010x}", status.0)),
    }
}

pub fn above_normal(above: bool) -> Result<(), String> {
    let class = match above {
        true => ABOVE_NORMAL_PRIORITY_CLASS,
        false => NORMAL_PRIORITY_CLASS,
    };
    // SAFETY: the pseudo handle of this process is always valid.
    unsafe { SetPriorityClass(GetCurrentProcess(), class) }.map_err(|e| e.to_string())
}

pub unsafe fn graphics_device(device: *mut c_void) -> Result<String, String> {
    // SAFETY: a COM object, as the caller promises; `from_raw_borrowed`
    // takes no reference of its own and answers `None` for null.
    let device = unsafe { IUnknown::from_raw_borrowed(&device) }.ok_or("there is no device")?;
    let device: IDXGIDevice = device.cast().map_err(|e| e.to_string())?;
    // SAFETY: calls on a live device, with a pointer to a local.
    unsafe {
        // The engine set its own when Windows let it.
        let set = device.GetGPUThreadPriority().unwrap_or(0);
        let raised = match set {
            0 => device.SetGPUThreadPriority(FIRST_OF_ITS_CLASS),
            _ => Ok(()),
        };
        let mut class = D3DKMT_SCHEDULINGPRIORITYCLASS::default();
        let _ = D3DKMTGetProcessSchedulingPriorityClass(GetCurrentProcess(), &mut class);
        Ok(format!(
            "graphics class {} of 5 (2 is normal), device priority {}{}",
            class.0,
            device.GetGPUThreadPriority().unwrap_or(0),
            raised
                .err()
                .map(|e| format!(" (raising it was refused: {e})"))
                .unwrap_or_default()
        ))
    }
}

#[cfg(test)]
mod tests {
    use windows::Win32::System::Threading::GetPriorityClass;

    use super::*;

    #[test]
    fn a_process_may_raise_itself_above_normal_and_go_back() {
        // SAFETY: the pseudo handle of this process is always valid.
        let class = || unsafe { GetPriorityClass(GetCurrentProcess()) };

        above_normal(true).unwrap();
        assert_eq!(class(), ABOVE_NORMAL_PRIORITY_CLASS.0);
        above_normal(false).unwrap();
        assert_eq!(class(), NORMAL_PRIORITY_CLASS.0);
    }

    #[test]
    fn windows_leaves_the_process_at_full_speed_when_asked() {
        full_speed().unwrap();
    }

    #[test]
    fn each_thing_asked_for_is_answered() {
        // What is granted depends on who runs the test; nothing may fail.
        let answers = ask();

        assert_eq!(answers.len(), 3);
        for answer in answers {
            assert!(
                answer.ends_with(": yes") || answer.contains(": no ("),
                "{answer}"
            );
        }
    }

    #[test]
    fn no_device_is_not_a_device() {
        // SAFETY: null is answered, not read.
        assert!(unsafe { graphics_device(std::ptr::null_mut()) }.is_err());
    }
}
