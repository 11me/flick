use std::env;
use std::ffi::{CString, OsString, c_char, c_int};
use std::io;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::ptr;

unsafe extern "C" {
    fn execve(path: *const c_char, argv: *const *const c_char, envp: *const *const c_char)
    -> c_int;
}

pub fn sanitize() -> io::Result<()> {
    let mut vars: Vec<_> = env::vars_os().collect();
    if !filter(&mut vars) {
        return Ok(());
    }

    // NSWorkspace inherits Flick's environment. Replace the process before AppKit starts.
    let executable = CString::new(env::current_exe()?.as_os_str().as_bytes())?;
    let args = env::args_os()
        .map(|arg| CString::new(arg.into_vec()))
        .collect::<Result<Vec<_>, _>>()?;
    let vars = vars
        .into_iter()
        .map(|(mut name, value)| {
            name.push("=");
            name.push(value);
            CString::new(name.into_vec())
        })
        .collect::<Result<Vec<_>, _>>()?;
    let argv = terminated_pointers(&args);
    let envp = terminated_pointers(&vars);

    // SAFETY: The path and strings are NUL-terminated and outlive both pointer arrays.
    // Both arrays end with a null pointer. execve uses envp without changing environ.
    unsafe { execve(executable.as_ptr(), argv.as_ptr(), envp.as_ptr()) };
    Err(io::Error::last_os_error())
}

fn terminated_pointers(strings: &[CString]) -> Vec<*const c_char> {
    strings
        .iter()
        .map(|string| string.as_ptr())
        .chain([ptr::null()])
        .collect()
}

fn filter(vars: &mut Vec<(OsString, OsString)>) -> bool {
    let original_len = vars.len();
    vars.retain(|(name, _)| {
        let name = name.as_bytes();
        name != b"ELECTRON_RUN_AS_NODE"
            && !name.starts_with(b"CODEX_")
            && !name.starts_with(b"T3CODE_")
            && !name.starts_with(b"CLAUDE_")
            && !name.starts_with(b"CLAUDECODE")
    });
    vars.len() != original_len
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removes_electron_and_agent_variables_only() {
        let kept: Vec<(OsString, OsString)> = [
            ("HOME".into(), "/example".into()),
            ("PATH".into(), "/bin:/usr/bin".into()),
            ("ELECTRON_RUN_AS_NODE_EXTRA".into(), "".into()),
            ("LOCAL_CODEX_SETTING".into(), "a=b".into()),
            (
                OsString::from_vec(b"LOCAL_\xff".to_vec()),
                OsString::from_vec(vec![0xff]),
            ),
        ]
        .into();
        let mut vars = kept.clone();
        vars.extend([
            ("ELECTRON_RUN_AS_NODE".into(), "".into()),
            ("CODEX_SESSION".into(), "example".into()),
            ("T3CODE_SESSION".into(), "example".into()),
            ("CLAUDE_SESSION".into(), "example".into()),
            ("CLAUDECODE".into(), "example".into()),
            ("CLAUDECODE_SESSION".into(), "example".into()),
            (OsString::from_vec(b"CODEX_\xff".to_vec()), "example".into()),
        ]);

        assert!(filter(&mut vars));
        assert_eq!(vars, kept);
        assert!(!filter(&mut vars));
    }
}
