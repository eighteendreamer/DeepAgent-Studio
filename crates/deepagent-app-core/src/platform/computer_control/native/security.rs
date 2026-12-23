#![allow(dead_code)]
//! Target token qualification only; never elevates or changes a token.
use deepagent_core::{CoreError, Result};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use windows_sys::Win32::{
    Foundation::HANDLE,
    Security::{
        GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, IsValidSid,
        TokenElevation, TokenIntegrityLevel, TOKEN_ELEVATION, TOKEN_MANDATORY_LABEL, TOKEN_QUERY,
    },
    System::{SystemServices::SECURITY_MANDATORY_MEDIUM_RID, Threading::OpenProcessToken},
};

const MAX_TOKEN_LABEL_BYTES: usize = 4096;

fn unavailable(operation: &str) -> CoreError {
    let error = std::io::Error::last_os_error();
    CoreError::invalid(format!(
        "computer_target_security_unavailable: {operation}: {error}"
    ))
}

fn validate_level(elevated: bool, integrity: u32) -> Result<()> {
    if elevated || integrity > SECURITY_MANDATORY_MEDIUM_RID as u32 {
        return Err(CoreError::invalid("computer_elevated_target_unsupported: elevated or above-medium integrity applications are outside this desktop profile; use a standard-user instance"));
    }
    Ok(())
}

pub(super) fn ensure_standard_process(process: HANDLE) -> Result<()> {
    let mut raw = std::ptr::null_mut();
    if unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut raw) } == 0 {
        return Err(unavailable("OpenProcessToken"));
    }
    let token_handle = unsafe { OwnedHandle::from_raw_handle(raw.cast()) };
    let token = token_handle.as_raw_handle().cast();
    let mut elevation: TOKEN_ELEVATION = unsafe { std::mem::zeroed() };
    let mut returned = 0;
    if unsafe {
        GetTokenInformation(
            token,
            TokenElevation,
            (&mut elevation as *mut TOKEN_ELEVATION).cast(),
            std::mem::size_of_val(&elevation) as u32,
            &mut returned,
        )
    } == 0
    {
        return Err(unavailable("GetTokenInformation(TokenElevation)"));
    }
    if returned as usize != std::mem::size_of_val(&elevation) {
        return Err(CoreError::invalid(
            "computer_target_security_unavailable: invalid token elevation data",
        ));
    }
    validate_level(elevation.TokenIsElevated != 0, integrity_level(token)?)
}

fn integrity_level(token: HANDLE) -> Result<u32> {
    let mut needed = 0;
    let mut returned = 0;
    unsafe {
        GetTokenInformation(
            token,
            TokenIntegrityLevel,
            std::ptr::null_mut(),
            0,
            &mut needed,
        )
    };
    if needed == 0 {
        return Err(unavailable("GetTokenInformation(TokenIntegrityLevel size)"));
    }
    if !(std::mem::size_of::<TOKEN_MANDATORY_LABEL>()..=MAX_TOKEN_LABEL_BYTES)
        .contains(&(needed as usize))
    {
        return Err(CoreError::invalid(
            "computer_target_security_unavailable: invalid token integrity data length",
        ));
    }
    // Token information contains an in-buffer SID pointer; retain aligned
    // storage until all SID access has finished, like the existing LPAC seam.
    let mut storage = vec![0usize; (needed as usize).div_ceil(std::mem::size_of::<usize>())];
    let capacity = (storage.len() * std::mem::size_of::<usize>()) as u32;
    if unsafe {
        GetTokenInformation(
            token,
            TokenIntegrityLevel,
            storage.as_mut_ptr().cast(),
            capacity,
            &mut returned,
        )
    } == 0
    {
        return Err(unavailable("GetTokenInformation(TokenIntegrityLevel)"));
    }
    if returned < std::mem::size_of::<TOKEN_MANDATORY_LABEL>() as u32 || returned > capacity {
        return Err(CoreError::invalid(
            "computer_target_security_unavailable: truncated token integrity data",
        ));
    }
    let label = unsafe { &*storage.as_ptr().cast::<TOKEN_MANDATORY_LABEL>() };
    let sid = label.Label.Sid;
    if sid.is_null() || unsafe { IsValidSid(sid) } == 0 {
        return Err(CoreError::invalid(
            "computer_target_security_unavailable: invalid integrity SID",
        ));
    }
    let count = unsafe { GetSidSubAuthorityCount(sid) };
    if count.is_null() || unsafe { *count } == 0 {
        return Err(CoreError::invalid(
            "computer_target_security_unavailable: missing integrity RID",
        ));
    }
    let rid = unsafe { GetSidSubAuthority(sid, u32::from(*count - 1)) };
    if rid.is_null() {
        return Err(CoreError::invalid(
            "computer_target_security_unavailable: missing integrity RID",
        ));
    }
    Ok(unsafe { *rid })
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::System::{
        SystemServices::{
            SECURITY_MANDATORY_HIGH_RID, SECURITY_MANDATORY_LOW_RID,
            SECURITY_MANDATORY_MEDIUM_PLUS_RID,
        },
        Threading::GetCurrentProcess,
    };

    #[test]
    fn elevation_and_integrity_are_independent_rejection_signals() {
        for level in [SECURITY_MANDATORY_LOW_RID, SECURITY_MANDATORY_MEDIUM_RID] {
            assert!(validate_level(false, level as u32).is_ok());
            assert!(validate_level(true, level as u32).is_err());
        }
        for elevated in [false, true] {
            for level in [
                SECURITY_MANDATORY_MEDIUM_PLUS_RID,
                SECURITY_MANDATORY_HIGH_RID as u32,
            ] {
                assert!(validate_level(elevated, level).is_err());
            }
        }
    }

    #[test]
    fn real_process_token_is_readable_and_invalid_handle_fails_closed() {
        let result = ensure_standard_process(unsafe { GetCurrentProcess() });
        if let Err(error) = result {
            assert!(
                error
                    .to_string()
                    .contains("computer_elevated_target_unsupported"),
                "real token inspection must succeed before the policy decision: {error}"
            );
        }
        let error = ensure_standard_process(std::ptr::null_mut()).unwrap_err();
        assert!(error
            .to_string()
            .contains("computer_target_security_unavailable"));
    }
}
