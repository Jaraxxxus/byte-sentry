use byte_sentry::object::{ObjectName, ScanObject};
use rustix::fd::AsFd;
use rustix::fs::{fstat, openat, statat, AtFlags, Dir, FileType, Mode, OFlags, CWD};
use std::ffi::OsStr;
use std::fs::File;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

pub enum Entry {
    Object(ScanObject),
    Skipped,
    Error(PathBuf, io::Error),
}

enum Opened {
    Directory(Dir),
    File(File),
    Skipped,
}

fn open_entry(parent: impl AsFd, name: &Path) -> io::Result<Opened> {
    let stat = statat(&parent, name, AtFlags::SYMLINK_NOFOLLOW)?;
    let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK;
    match FileType::from_raw_mode(stat.st_mode) {
        FileType::Directory => {
            let fd = openat(parent, name, flags | OFlags::DIRECTORY, Mode::empty())?;
            Ok(Opened::Directory(Dir::new(fd)?))
        }
        FileType::RegularFile => {
            let fd = openat(parent, name, flags, Mode::empty())?;
            if FileType::from_raw_mode(fstat(&fd)?.st_mode) != FileType::RegularFile {
                return Err(io::Error::other("путь больше не указывает на обычный файл"));
            }
            Ok(Opened::File(fd.into()))
        }
        _ => Ok(Opened::Skipped),
    }
}

// Only the active directory and its ancestors are kept open.
pub fn walk(root: PathBuf, mut emit: impl FnMut(Entry) -> bool) {
    // A trailing slash would make the OS resolve a final symlink as a directory.
    let bytes = root.as_os_str().as_bytes();
    let end = bytes
        .iter()
        .rposition(|&byte| byte != b'/')
        .map_or(usize::from(!bytes.is_empty()), |index| index + 1);
    let name = Path::new(OsStr::from_bytes(&bytes[..end]));
    let mut next = (open_entry(CWD, name), root);
    let mut directories = Vec::new();

    loop {
        let (opened, path) = next;
        let keep_walking = match opened {
            Ok(Opened::Directory(directory)) => {
                directories.push((directory, path));
                true
            }
            Ok(Opened::File(file)) => {
                emit(Entry::Object(ScanObject::new(ObjectName::new(path), file)))
            }
            Ok(Opened::Skipped) => emit(Entry::Skipped),
            Err(error) => emit(Entry::Error(path, error)),
        };
        if !keep_walking {
            return;
        }

        next = loop {
            let Some((directory, path)) = directories.last_mut() else {
                return;
            };
            match directory.read() {
                Some(Ok(entry)) => {
                    let bytes = entry.file_name().to_bytes();
                    if matches!(bytes, b"." | b"..") {
                        continue;
                    }
                    let name = Path::new(OsStr::from_bytes(bytes));
                    let opened = directory
                        .fd()
                        .map_err(io::Error::from)
                        .and_then(|fd| open_entry(fd, name));
                    break (opened, path.join(name));
                }
                Some(Err(error)) => {
                    let (_, path) = directories.pop().expect("active directory");
                    break (Err(error.into()), path);
                }
                None => {
                    directories.pop();
                }
            }
        };
    }
}
