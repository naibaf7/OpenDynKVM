//! Start `opendyn-kvm --tray` when the user logs in (software.md §9). A setting of this computer and user, not of the
//! KVM, whose config both PCs share.
//!
//! - **Windows:** the value [`NAME`] under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, as the installer
//!   writes it. If the entry was switched off in Task Manager (`...\Explorer\StartupApproved\Run`), it counts as off,
//!   and switching it on here clears that.
//! - **Linux:** an XDG autostart entry, `$XDG_CONFIG_HOME/autostart/opendyn-kvm.desktop` (`~/.config/...`), with
//!   this executable's path. If a package update replaced the executable while this copy runs, Linux reports its path
//!   with " (deleted)" after it; the entry gets the path without, which is where the new one is.
//! - **macOS:** a launch agent, `~/Library/LaunchAgents/`[`BUNDLE_ID`]`.plist`, run at load (each login) with this
//!   executable's path (inside the app bundle). Switched off in System Settings, General, Login Items, it stays there
//!   and counts as on here.

use std::io;
use std::path::Path;

/// Name of the Run value (Windows) and of the desktop entry (Linux, plus `.desktop`).
pub const NAME: &str = "OpenDynKVM";
/// The command line option that starts in the tray, without a window.
pub const TRAY_ARG: &str = "--tray";
/// The app's identifier on macOS: its bundle's (`xtask package --macos`) and its launch agent's label.
pub const BUNDLE_ID: &str = "org.opendynkvm.opendyn-kvm";

/// Marks the menu entry `cargo xtask desktop` writes for a development build, so that only that one is ever removed.
pub const DEV_MARK: &str = "X-OpenDynKVM-Development=true";

/// Linux: when this is the installed program (under `/usr`), removes the development build's menu entry and icons
/// (`cargo xtask desktop`) from `$XDG_DATA_HOME`. Named like the package's, they would hide them: the menu would say
/// "development build" and start `target/debug/opendyn-kvm`. A package can't reach into home folders, so the program
/// does it on its first start after the install. Returns what it removed.
pub fn retire_development_entry() -> Vec<std::path::PathBuf> {
    #[cfg(target_os = "linux")]
    {
        let installed = std::env::current_exe().is_ok_and(|e| replaced_exe(&e).starts_with("/usr/"));
        let share = std::env::var_os("XDG_DATA_HOME")
            .map(std::path::PathBuf::from)
            .filter(|d| d.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".local/share")));
        match share {
            Some(share) if installed => {
                let removed = retire_in(&share);
                if !removed.is_empty() {
                    // Let the desktop notice now (KDE's service cache, the MIME cache elsewhere); in the background.
                    let apps = share.join("applications");
                    std::thread::spawn(move || {
                        for (tool, args) in [
                            ("kbuildsycoca6", vec![]),
                            ("kbuildsycoca5", vec![]),
                            ("update-desktop-database", vec![apps.into_os_string()]),
                        ] {
                            let _ = std::process::Command::new(tool)
                                .args(args)
                                .stdout(std::process::Stdio::null())
                                .stderr(std::process::Stdio::null())
                                .status();
                        }
                    });
                }
                removed
            }
            _ => Vec::new(),
        }
    }
    #[cfg(not(target_os = "linux"))]
    Vec::new()
}

/// The development entry under `share` and, if it was there, the icons of the same name.
#[cfg(any(target_os = "linux", test))]
fn retire_in(share: &Path) -> Vec<std::path::PathBuf> {
    let entry = share.join("applications/opendyn-kvm.desktop");
    let ours = std::fs::read_to_string(&entry).is_ok_and(|t| t.lines().any(|l| l.trim() == DEV_MARK));
    if !ours || std::fs::remove_file(&entry).is_err() {
        return Vec::new();
    }
    let mut removed = vec![entry];
    let sizes = std::fs::read_dir(share.join("icons/hicolor")).into_iter().flatten().flatten();
    for size in sizes {
        for name in ["opendyn-kvm.png", "opendyn-kvm.svg"] {
            let icon = size.path().join("apps").join(name);
            if std::fs::remove_file(&icon).is_ok() {
                removed.push(icon);
            }
        }
    }
    removed
}

/// Whether this platform has autostart support here.
pub const fn supported() -> bool {
    cfg!(any(windows, target_os = "linux", target_os = "macos"))
}

/// Whether `opendyn-kvm` starts when the user logs in.
pub fn is_enabled() -> bool {
    imp::is_enabled()
}

/// Starts this `opendyn-kvm` executable at login, in the tray (`enabled`), or stops doing so.
pub fn set(enabled: bool) -> io::Result<()> {
    imp::set(enabled, &std::env::current_exe()?)
}

#[cfg(target_os = "linux")]
mod imp {
    use super::*;

    fn dir() -> Option<std::path::PathBuf> {
        crate::local::config_home().map(|c| c.join("autostart"))
    }

    pub fn is_enabled() -> bool {
        dir().is_some_and(|d| enabled_in(&d))
    }

    pub fn set(enabled: bool, exe: &Path) -> io::Result<()> {
        let d = dir().ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no HOME or XDG_CONFIG_HOME"))?;
        set_in(&d, enabled, &replaced_exe(exe))
    }
}

/// `exe` as `/proc/self/exe` gives it, without the " (deleted)" Linux adds once the file was replaced.
#[cfg(any(target_os = "linux", test))]
fn replaced_exe(exe: &Path) -> std::path::PathBuf {
    let s = exe.to_string_lossy();
    match s.strip_suffix(" (deleted)") {
        Some(path) => path.into(),
        None => exe.into(),
    }
}

#[cfg(any(target_os = "linux", test))]
fn entry_path(dir: &Path) -> std::path::PathBuf {
    dir.join("opendyn-kvm.desktop")
}

/// An argument for a desktop entry's `Exec=` key (desktop entry specification, "The Exec key").
pub fn exec_quote(arg: &str) -> String {
    if arg.chars().all(|c| c.is_ascii_alphanumeric() || "/._-+:,".contains(c)) {
        return arg.into();
    }
    let mut out = String::from("\"");
    for c in arg.chars() {
        if matches!(c, '"' | '`' | '$' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('"');
    // Inside a desktop entry value a backslash itself is escaped once more.
    out.replace('\\', "\\\\")
}

#[cfg(any(target_os = "linux", test))]
fn entry(exe: &Path) -> String {
    format!(
        "[Desktop Entry]\nType=Application\nName={NAME}\nComment=KVM switch control in the tray\n\
         Exec={} {TRAY_ARG}\nIcon=opendyn-kvm\nTerminal=false\nX-GNOME-Autostart-enabled=true\n",
        exec_quote(&exe.to_string_lossy())
    )
}

#[cfg(any(target_os = "linux", test))]
fn enabled_in(dir: &Path) -> bool {
    std::fs::read_to_string(entry_path(dir)).is_ok_and(|text| {
        let off = |line: &str| {
            let line = line.trim().replace(' ', "");
            line.eq_ignore_ascii_case("Hidden=true") || line.eq_ignore_ascii_case("X-GNOME-Autostart-enabled=false")
        };
        !text.lines().any(off)
    })
}

#[cfg(any(target_os = "linux", test))]
fn set_in(dir: &Path, enabled: bool, exe: &Path) -> io::Result<()> {
    if enabled {
        std::fs::create_dir_all(dir)?;
        std::fs::write(entry_path(dir), entry(exe))
    } else {
        match std::fs::remove_file(entry_path(dir)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }
}

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;

    use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
    use windows_sys::Win32::System::Registry::{
        HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_BINARY, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
    };

    use super::*;

    const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    /// The command the Run value holds (the installer writes the same).
    pub fn command(exe: &Path) -> String {
        format!("\"{}\" {TRAY_ARG}", exe.display())
    }

    pub fn is_enabled() -> bool {
        is_enabled_named(NAME)
    }

    pub fn set(enabled: bool, exe: &Path) -> io::Result<()> {
        set_named(NAME, enabled, exe)
    }

    /// [`is_enabled`] for the Run value `name` (the tests use one of their own, and leave the user's alone).
    pub(super) fn is_enabled_named(name: &str) -> bool {
        let (run, approved, name) = (wide(RUN), wide(APPROVED), wide(name));
        let mut len = 0u32;
        // SAFETY: valid NUL-terminated strings; no data buffer, so only the size is written.
        let present = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                run.as_ptr(),
                name.as_ptr(),
                RRF_RT_REG_SZ,
                core::ptr::null_mut(),
                core::ptr::null_mut(),
                &mut len,
            )
        } == ERROR_SUCCESS;
        // Task Manager's switch: first byte 2 = enabled, 3 = disabled.
        let mut flags = [0u8; 12];
        let mut flen = flags.len() as u32;
        // SAFETY: `flags` holds `flen` bytes.
        let read = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                approved.as_ptr(),
                name.as_ptr(),
                RRF_RT_REG_BINARY,
                core::ptr::null_mut(),
                flags.as_mut_ptr() as *mut c_void,
                &mut flen,
            )
        } == ERROR_SUCCESS;
        present && !(read && flen > 0 && flags[0] & 1 == 1)
    }

    pub(super) fn set_named(name: &str, enabled: bool, exe: &Path) -> io::Result<()> {
        let (run, approved, name) = (wide(RUN), wide(APPROVED), wide(name));
        let err = |e: u32| if e == ERROR_SUCCESS { Ok(()) } else { Err(io::Error::from_raw_os_error(e as i32)) };
        if enabled {
            let cmd = wide(&command(exe));
            // SAFETY: `cmd` is a NUL-terminated UTF-16 string of `cmd.len()` units; the key is created if missing.
            err(unsafe {
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    run.as_ptr(),
                    name.as_ptr(),
                    REG_SZ,
                    cmd.as_ptr() as *const c_void,
                    (cmd.len() * 2) as u32,
                )
            })?;
            // A "disabled" left behind by Task Manager would otherwise keep it off.
            // SAFETY: valid NUL-terminated strings.
            unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, approved.as_ptr(), name.as_ptr()) };
            Ok(())
        } else {
            // SAFETY: valid NUL-terminated strings.
            match unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, run.as_ptr(), name.as_ptr()) } {
                ERROR_FILE_NOT_FOUND => Ok(()),
                e => err(e),
            }
        }
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use super::*;

    fn path() -> Option<std::path::PathBuf> {
        let home = std::env::var_os("HOME")?;
        Some(Path::new(&home).join("Library/LaunchAgents").join(format!("{BUNDLE_ID}.plist")))
    }

    pub fn is_enabled() -> bool {
        path().is_some_and(|p| p.exists())
    }

    pub fn set(enabled: bool, exe: &Path) -> io::Result<()> {
        let p = path().ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no HOME"))?;
        if enabled {
            if let Some(d) = p.parent() {
                std::fs::create_dir_all(d)?;
            }
            std::fs::write(p, launch_agent(exe))
        } else {
            match std::fs::remove_file(p) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            }
        }
    }
}

/// The launch agent that starts `exe` in the tray at each login (macOS).
#[cfg(any(target_os = "macos", test))]
fn launch_agent(exe: &Path) -> String {
    let xml = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n<dict>\n\
         \t<key>Label</key>\n\t<string>{BUNDLE_ID}</string>\n\
         \t<key>ProgramArguments</key>\n\t<array>\n\
         \t\t<string>{}</string>\n\t\t<string>{TRAY_ARG}</string>\n\t</array>\n\
         \t<key>RunAtLoad</key>\n\t<true/>\n\
         \t<key>ProcessType</key>\n\t<string>Interactive</string>\n\
         </dict>\n</plist>\n",
        xml(&exe.to_string_lossy())
    )
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
mod imp {
    use super::*;

    pub fn is_enabled() -> bool {
        false
    }

    pub fn set(_enabled: bool, _exe: &Path) -> io::Result<()> {
        Err(io::Error::new(io::ErrorKind::Unsupported, "autostart is only set up on Windows, macOS and Linux"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_entry_round_trip() {
        let dir = std::env::temp_dir().join(format!("odkvmctl-autostart-{}", std::process::id()));
        let exe = Path::new("/opt/Open Dyn/opendyn-kvm");
        assert!(!enabled_in(&dir));
        set_in(&dir, true, exe).unwrap();
        assert!(enabled_in(&dir));
        let text = std::fs::read_to_string(entry_path(&dir)).unwrap();
        assert!(text.contains("Exec=\"/opt/Open Dyn/opendyn-kvm\" --tray\n"), "{text}");
        // Switched off by the desktop's own settings: counts as off.
        std::fs::write(entry_path(&dir), text + "Hidden=true\n").unwrap();
        assert!(!enabled_in(&dir));
        set_in(&dir, false, exe).unwrap();
        set_in(&dir, false, exe).unwrap();
        assert!(!entry_path(&dir).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_the_development_entry_is_retired() {
        let share = std::env::temp_dir().join(format!("odkvmctl-devmenu-{}", std::process::id()));
        let (apps, icons) = (share.join("applications"), share.join("icons/hicolor/48x48/apps"));
        std::fs::create_dir_all(&apps).unwrap();
        std::fs::create_dir_all(&icons).unwrap();
        let entry = apps.join("opendyn-kvm.desktop");
        // A user's own entry of that name (no mark) stays, and so do the icons.
        std::fs::write(&entry, "[Desktop Entry]\nName=OpenDynKVM\n").unwrap();
        std::fs::write(icons.join("opendyn-kvm.png"), b"png").unwrap();
        assert!(retire_in(&share).is_empty());
        assert!(entry.exists() && icons.join("opendyn-kvm.png").exists());
        std::fs::write(&entry, format!("[Desktop Entry]\nName=OpenDynKVM (development build)\n{DEV_MARK}\n")).unwrap();
        assert_eq!(retire_in(&share), [entry.clone(), icons.join("opendyn-kvm.png")]);
        assert!(!entry.exists() && !icons.join("opendyn-kvm.png").exists());
        let _ = std::fs::remove_dir_all(&share);
    }

    #[test]
    fn the_launch_agent_starts_this_executable_in_the_tray() {
        let text = launch_agent(Path::new("/Applications/Open & Dyn.app/Contents/MacOS/opendyn-kvm"));
        let program = "<string>/Applications/Open &amp; Dyn.app/Contents/MacOS/opendyn-kvm</string>";
        assert!(text.contains("<string>org.opendynkvm.opendyn-kvm</string>"), "{text}");
        assert!(text.contains(&format!("{program}\n\t\t<string>--tray</string>")), "{text}");
        assert!(text.contains("<key>RunAtLoad</key>\n\t<true/>"), "{text}");
    }

    #[test]
    fn exec_arguments_are_quoted() {
        assert_eq!(exec_quote("/usr/bin/opendyn-kvm"), "/usr/bin/opendyn-kvm");
        assert_eq!(exec_quote("/a b/$x"), "\"/a b/\\\\$x\"");
    }

    #[test]
    fn a_replaced_executable_is_started_from_its_path() {
        let gone = Path::new("/usr/bin/opendyn-kvm (deleted)");
        assert_eq!(replaced_exe(gone), Path::new("/usr/bin/opendyn-kvm"));
        assert_eq!(replaced_exe(Path::new("/opt/x/opendyn-kvm")), Path::new("/opt/x/opendyn-kvm"));
    }

    /// Under a Run value of its own: the user's own setting stays as it is.
    #[cfg(windows)]
    #[test]
    fn run_value_round_trip() {
        let name = format!("{NAME}-test-{}", std::process::id());
        let exe = Path::new(r"C:\Program Files\OpenDynKVM\opendyn-kvm.exe");
        let before = is_enabled();
        imp::set_named(&name, true, exe).unwrap();
        assert!(imp::is_enabled_named(&name));
        imp::set_named(&name, false, exe).unwrap();
        assert!(!imp::is_enabled_named(&name));
        imp::set_named(&name, false, exe).unwrap();
        assert_eq!(is_enabled(), before);
    }
}
