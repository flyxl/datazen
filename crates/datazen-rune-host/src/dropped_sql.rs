//! Read a text draft from a user-dropped file without starting SQL execution.
use std::{io::Read, path::PathBuf, sync::mpsc};

const LIMIT: u64 = 2 * 1024 * 1024;
const INVALID: &str = "Choose one regular UTF-8 SQL file of at most 2 MiB.";
const UNREADABLE: &str = "Could not read the dropped SQL file.";

pub(crate) fn read(path: PathBuf) -> Result<mpsc::Receiver<Result<String, String>>, String> {
    if !path.is_absolute()
        || !path
            .extension()
            .and_then(|suffix| suffix.to_str())
            .is_some_and(|suffix| suffix.eq_ignore_ascii_case("sql"))
    {
        return Err(INVALID.into());
    }
    let (sender, receiver) = mpsc::channel();
    std::thread::Builder::new()
        .name("datazen-sql-draft".into())
        .spawn(move || {
            let _ = sender.send(read_text(path).map_err(str::to_owned));
        })
        .map_err(|_| UNREADABLE.to_owned())?;
    Ok(receiver)
}

fn read_text(path: PathBuf) -> Result<String, &'static str> {
    #[cfg(unix)]
    let file = {
        use rustix::fs::{open, Mode, OFlags};
        open(
            &path,
            OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map(std::fs::File::from)
        .map_err(|_| UNREADABLE)?
    };
    #[cfg(not(unix))]
    let file = {
        if !std::fs::symlink_metadata(&path)
            .map_err(|_| UNREADABLE)?
            .is_file()
        {
            return Err(INVALID);
        }
        std::fs::File::open(path).map_err(|_| UNREADABLE)?
    };
    let metadata = file.metadata().map_err(|_| UNREADABLE)?;
    if !metadata.is_file() || metadata.len() > LIMIT {
        return Err(INVALID);
    }
    let mut bytes = Vec::new();
    file.take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| UNREADABLE)?;
    if bytes.len() as u64 > LIMIT || bytes.contains(&0) {
        return Err(INVALID);
    }
    let sql = String::from_utf8(bytes).map_err(|_| INVALID)?;
    Ok(sql.strip_prefix('\u{feff}').unwrap_or(&sql).into())
}
