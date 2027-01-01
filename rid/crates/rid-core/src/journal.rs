//! Keep a recovery record if the process exits during the move.
use std::{
    fs,
    io::{self, Write},
    path::Path,
};
pub fn transfer(
    d: &Path,
    record: &[u8],
    change: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    fs::create_dir(d)?;
    let mut file = fs::File::create_new(d.join("record.tmp"))?;
    file.write_all(record)?;
    file.sync_all()?;
    drop(file);
    fs::rename(d.join("record.tmp"), d.join("record.json"))?;
    if let Err(e) = change() {
        let _ = fs::remove_file(d.join("record.json"));
        let _ = fs::remove_dir(d);
        return Err(e);
    }
    Ok(())
}
pub fn restore_file(from: &Path, to: &Path) -> io::Result<()> {
    if to.try_exists()? {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "Restore conflict",
        ));
    }
    #[cfg(windows)]
    {
        // MoveFileW refuses an existing destination even if it appeared after the check.
        unsafe {
            windows::Win32::Storage::FileSystem::MoveFileW(
                &windows::core::HSTRING::from(from),
                &windows::core::HSTRING::from(to),
            )
        }
        .map_err(io::Error::other)
    }
    #[cfg(not(windows))]
    {
        fs::hard_link(from, to)?;
        fs::remove_file(from)
    }
}
