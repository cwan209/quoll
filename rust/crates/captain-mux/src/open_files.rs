//! How many files are open on this computer, and in which programs. Read from the kernel without a
//! new process and, on macOS, without a file of its own: it must work when none can be opened.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Process {
    pub pid: i32,
    pub parent: i32,
    /// Its name only: a path or its arguments may say what the person works on.
    pub name: String,
    /// `None`: another user's, which the system does not show.
    pub files: Option<u64>,
}

/// Files open on the whole computer, and how many there may be.
#[must_use]
pub fn in_system() -> Option<(u64, u64)> {
    sys::in_system()
}

#[must_use]
pub fn processes() -> Vec<Process> {
    sys::processes()
}

#[cfg(target_os = "macos")]
mod sys {
    use std::ffi::{CStr, c_void};
    use std::mem::{size_of, zeroed};
    use std::ptr::null_mut;

    use super::Process;

    #[allow(unsafe_code)]
    fn sysctl(name: &CStr) -> Option<u64> {
        let mut value: libc::c_int = 0;
        let mut size = size_of::<libc::c_int>();
        // SAFETY: `value` has room for the `size` bytes, and nothing is set.
        let rc = unsafe {
            libc::sysctlbyname(
                name.as_ptr(),
                (&raw mut value).cast::<c_void>(),
                &raw mut size,
                null_mut(),
                0,
            )
        };
        (rc == 0).then(|| u64::try_from(value).ok())?
    }

    pub fn in_system() -> Option<(u64, u64)> {
        Some((sysctl(c"kern.num_files")?, sysctl(c"kern.maxfiles")?))
    }

    #[allow(unsafe_code)]
    fn pids() -> Vec<i32> {
        // SAFETY: a null buffer asks for the number of processes.
        let n = unsafe { libc::proc_listallpids(null_mut(), 0) };
        // Some may start in between.
        let mut pids = vec![0_i32; usize::try_from(n).unwrap_or(0) + 64];
        let bytes = i32::try_from(pids.len() * size_of::<i32>()).unwrap_or(0);
        // SAFETY: the buffer holds `bytes` bytes.
        let n = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast::<c_void>(), bytes) };
        pids.truncate(usize::try_from(n).unwrap_or(0));
        pids.retain(|p| *p > 0);
        pids
    }

    #[allow(unsafe_code)]
    fn files(pid: i32) -> Option<u64> {
        const ONE: usize = size_of::<libc::proc_fdinfo>();
        // SAFETY: a null buffer asks for the size, which has some room to spare.
        let room = unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDLISTFDS, 0, null_mut(), 0) };
        let room = usize::try_from(room).ok().filter(|n| *n > 0)?;
        let mut buf = vec![0_u8; room];
        let bytes = i32::try_from(room).ok()?;
        // SAFETY: the buffer holds `bytes` bytes, and only its length is read.
        let used = unsafe {
            libc::proc_pidinfo(
                pid,
                libc::PROC_PIDLISTFDS,
                0,
                buf.as_mut_ptr().cast::<c_void>(),
                bytes,
            )
        };
        let used = usize::try_from(used).ok().filter(|n| *n > 0)?;
        u64::try_from(used / ONE).ok()
    }

    fn text(chars: &[libc::c_char]) -> String {
        let bytes = chars.iter().take_while(|c| **c != 0);
        let bytes: Vec<u8> = bytes.map(|c| c.to_ne_bytes()[0]).collect();
        String::from_utf8_lossy(&bytes).into_owned()
    }

    #[allow(unsafe_code)]
    fn process(pid: i32) -> Process {
        // SAFETY: plain numbers and characters, for which zero is a value.
        let mut info: libc::proc_bsdinfo = unsafe { zeroed() };
        let size = i32::try_from(size_of::<libc::proc_bsdinfo>()).unwrap_or(0);
        // SAFETY: `info` holds `size` bytes.
        let got = unsafe {
            libc::proc_pidinfo(
                pid,
                libc::PROC_PIDTBSDINFO,
                0,
                (&raw mut info).cast::<c_void>(),
                size,
            )
        };
        let known = got == size;
        let name = if info.pbi_name[0] == 0 {
            text(&info.pbi_comm)
        } else {
            text(&info.pbi_name)
        };
        Process {
            pid,
            parent: i32::try_from(info.pbi_ppid).unwrap_or(0),
            name,
            files: known.then(|| files(pid)).flatten(),
        }
    }

    pub fn processes() -> Vec<Process> {
        pids().into_iter().map(process).collect()
    }
}

#[cfg(not(target_os = "macos"))]
mod sys {
    use std::fs;

    use super::Process;

    pub fn in_system() -> Option<(u64, u64)> {
        let all = fs::read_to_string("/proc/sys/fs/file-nr").ok()?;
        let mut n = all.split_whitespace().map(|n| n.parse().ok());
        Some((n.next()??, n.nth(1)??))
    }

    fn process(pid: i32) -> Option<Process> {
        // `pid (name) state parent …`; a name may hold blanks and brackets.
        let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        let (before, after) = stat.rsplit_once(')')?;
        let files = fs::read_dir(format!("/proc/{pid}/fd")).ok();
        Some(Process {
            pid,
            parent: after.split_whitespace().nth(1)?.parse().ok()?,
            name: before.split_once('(')?.1.to_owned(),
            files: files.and_then(|d| u64::try_from(d.count()).ok()),
        })
    }

    pub fn processes() -> Vec<Process> {
        let all = fs::read_dir("/proc").into_iter().flatten().flatten();
        all.filter_map(|e| process(e.file_name().to_str()?.parse().ok()?))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_is_seen_with_the_files_it_opens() {
        let me = i32::try_from(std::process::id()).unwrap();
        let own = || processes().into_iter().find(|p| p.pid == me).unwrap();
        let before = own();
        let open: Vec<_> = (0..200)
            .map(|_| std::fs::File::open("/dev/null").unwrap())
            .collect();
        let with = own().files.unwrap();
        // Other tests of this process open some of their own meanwhile.
        let more = with - before.files.unwrap();
        assert!((150..250).contains(&more), "{more}");
        drop(open);
        assert!(own().files.unwrap() < with - 150);
        assert!(before.parent > 0);
        assert!(!before.name.is_empty() && !before.name.contains('/'));
    }

    #[test]
    fn the_whole_computer_has_a_count_and_a_limit() {
        let (open, most) = in_system().unwrap();
        assert!(open > 0 && open < most, "{open} of {most}");
    }
}
