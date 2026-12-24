//! B15c: the mount table, for the folder searches' skipped mount points
//! (Bruno's `collection-search/mount-points.js`): network drives, FUSE
//! file systems and removable media are not walked into. Read from
//! /proc/self/mountinfo on Linux and `/sbin/mount` on macOS; Windows has
//! no skipped mount points (as in Bruno, outside "Search my whole
//! computer", which the native app does not offer).
use std::{
    io::Read,
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

const NETWORK_FILE_SYSTEMS: [&str; 16] = [
    "nfs", "nfs4", "smbfs", "smb3", "cifs", "afpfs", "afp", "webdav", "davfs", "davfs2", "sshfs",
    "ftpfs", "ncpfs", "coda", "9p", "autofs",
];
const MAC_NETWORK_FILE_SYSTEMS: [&str; 11] = [
    "smbfs", "nfs", "afpfs", "webdav", "autofs", "macfuse", "osxfuse", "fuse-t", "fuse", "ftp",
    "cifs",
];
const LINUX_EXTRA_NETWORK_FILE_SYSTEMS: [&str; 6] = [
    "afs",
    "ceph",
    "virtiofs",
    "fuse.sshfs",
    "fuse.gvfsd-fuse",
    "fuse.portal",
];
const LINUX_LOCAL_FILE_SYSTEMS: [&str; 16] = [
    "ext2",
    "ext3",
    "ext4",
    "xfs",
    "btrfs",
    "f2fs",
    "zfs",
    "bcachefs",
    "vfat",
    "exfat",
    "ntfs",
    "ntfs3",
    "fuseblk",
    "jfs",
    "ecryptfs",
    "fuse.gocryptfs",
];
const LINUX_LOCAL_FUSE_EXTRA: [&str; 2] = ["fuse.encfs", "fuse.cryfs"];
const MAC_REMOVABLE_PREFIXES: [&str; 1] = ["/Volumes/"];
const LINUX_REMOVABLE_PREFIXES: [&str; 3] = ["/media/", "/mnt/", "/run/media/"];

/// What a mount is (Bruno's mount kinds).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MountKind {
    Local,
    Removable,
    Network,
    Cloud,
    System,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mount {
    pub path: String,
    pub file_system: String,
    pub options: Vec<String>,
    pub kind: MountKind,
}

fn linux_network(fs: &str) -> bool {
    NETWORK_FILE_SYSTEMS.contains(&fs) || LINUX_EXTRA_NETWORK_FILE_SYSTEMS.contains(&fs)
}

fn volume_point(point: &str, prefixes: &[&str]) -> bool {
    prefixes
        .iter()
        .any(|p| point == &p[..p.len() - 1] || point.starts_with(p))
}

fn linux_kind(point: &str, fs: &str) -> MountKind {
    if linux_network(fs) {
        MountKind::Network
    } else if LINUX_LOCAL_FILE_SYSTEMS.contains(&fs) || LINUX_LOCAL_FUSE_EXTRA.contains(&fs) {
        if volume_point(point, &LINUX_REMOVABLE_PREFIXES) {
            MountKind::Removable
        } else {
            MountKind::Local
        }
    } else if fs == "tmpfs" && (point == "/tmp" || point == "/var/tmp") {
        MountKind::Local
    } else if fs.starts_with("fuse.") {
        MountKind::Cloud
    } else {
        MountKind::System
    }
}

/// `decodeMountPath`: mountinfo's `\040`-style escapes.
fn decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let octal = (bytes[i] == b'\\' && i + 3 < bytes.len())
            .then(|| &bytes[i + 1..i + 4])
            .filter(|d| d.iter().all(|b| (b'0'..=b'7').contains(b)))
            .map(|d| d.iter().fold(0u32, |n, b| n * 8 + u32::from(b - b'0')))
            .and_then(|n| u8::try_from(n).ok());
        if let Some(byte) = octal {
            out.push(byte);
            i += 4;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `parseMountInfoLine` over a whole /proc/self/mountinfo.
pub fn parse_linux(text: &str) -> Vec<Mount> {
    text.lines()
        .filter_map(|line| {
            let sep = line.find(" - ")?;
            let fields: Vec<&str> = line[..sep].split(' ').collect();
            let fs = line[sep + 3..]
                .split(' ')
                .next()
                .filter(|f| !f.is_empty())?;
            if fields.len() < 6 {
                return None;
            }
            let path = decode(fields[4]);
            Some(Mount {
                kind: linux_kind(&path, fs),
                path,
                file_system: fs.to_owned(),
                options: fields[5].split(',').map(str::to_owned).collect(),
            })
        })
        .collect()
}

fn mac_kind(point: &str, fs: &str, options: &[String]) -> MountKind {
    let has = |o: &str| options.iter().any(|x| x == o);
    if MAC_NETWORK_FILE_SYSTEMS.contains(&fs) || !has("local") {
        MountKind::Network
    } else if has("nobrowse")
        || has("automounted")
        || point == "/dev"
        || point.starts_with("/System/Volumes/")
    {
        MountKind::System
    } else if volume_point(point, &MAC_REMOVABLE_PREFIXES) {
        MountKind::Removable
    } else {
        MountKind::Local
    }
}

/// `parseMacMounts`: lines of `/sbin/mount`, `dev on /point (fs, opts)`.
pub fn parse_mac(text: &str) -> Vec<Mount> {
    text.lines()
        .filter_map(|line| {
            let line = line.strip_suffix(')')?;
            let open = line.rfind(" (")?;
            let flags = &line[open + 2..];
            if flags.contains('(') || flags.contains(')') {
                return None;
            }
            let head = &line[..open];
            let on = head.find(" on ")?;
            if on == 0 {
                return None;
            }
            let path = head[on + 4..].to_owned();
            if path.is_empty() {
                return None;
            }
            let mut parts = flags.split(", ");
            let fs = parts.next()?.to_owned();
            let options: Vec<String> = parts.map(str::to_owned).collect();
            Some(Mount {
                kind: mac_kind(&path, &fs, &options),
                path,
                file_system: fs,
                options,
            })
        })
        .collect()
}

/// Run a fixed program (no shell, nothing from the user) and return its
/// standard output, or `None` when it fails or outlasts `timeout` (then
/// it is killed), like Bruno's `runCommand`.
pub fn command_output(program: &Path, args: &[&str], timeout: Duration) -> Option<String> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut out = Vec::new();
        let _ = (&mut stdout).take(4 * 1024 * 1024).read_to_end(&mut out);
        let _ = tx.send(out);
    });
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let left = timeout
                    .saturating_sub(start.elapsed())
                    .max(Duration::from_millis(100));
                let out = rx.recv_timeout(left).ok()?;
                return status
                    .success()
                    .then(|| String::from_utf8_lossy(&out).into_owned());
            }
            Ok(None) if start.elapsed() < timeout => std::thread::sleep(Duration::from_millis(10)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

/// `readMountTable` for this computer.
pub fn read_table() -> Vec<Mount> {
    if cfg!(target_os = "linux") {
        parse_linux(&std::fs::read_to_string("/proc/self/mountinfo").unwrap_or_default())
    } else if cfg!(target_os = "macos") {
        parse_mac(
            &command_output(Path::new("/sbin/mount"), &[], Duration::from_secs(3))
                .unwrap_or_default(),
        )
    } else {
        vec![]
    }
}

/// `skippedMountPointsOf`: the mount points a search does not go into.
/// For My computer (`my_computer`), local mounts are kept as in Bruno's
/// scan.
pub fn skipped_points(mounts: &[Mount], my_computer: bool) -> Vec<String> {
    let prefixes: &[&str] = if cfg!(target_os = "macos") {
        &MAC_REMOVABLE_PREFIXES
    } else {
        &LINUX_REMOVABLE_PREFIXES
    };
    mounts
        .iter()
        .filter(|m| {
            linux_network(&m.file_system)
                || m.file_system.contains("fuse")
                || m.options.iter().any(|o| o == "nobrowse")
                || (m.path != "/" && prefixes.iter().any(|p| m.path.starts_with(p)))
        })
        .filter(|m| !my_computer || m.kind != MountKind::Local)
        .map(|m| m.path.clone())
        .collect()
}
