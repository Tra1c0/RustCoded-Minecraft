//! The system's Open dialog (`GetOpenFileNameW`), for the files the game asks the player to pick:
//! a mod to import on the Mods screen. It is modal over the game's window and blocks the calling
//! thread, which must own that window (its thread has OLE initialized for drag and drop).

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_HIDEREADONLY, OFN_NOCHANGEDIR,
    OFN_PATHMUSTEXIST, OPENFILENAMEW,
};

/// Room for the longest path Windows names, in UTF-16 units.
const PATH_UNITS: usize = 32768;

/// Asks for one existing file with the dialog titled `title`, owned by the window at `owner` (or
/// by none), listing the files that match `pattern` (`*.hmod`) under `filter`'s name. `None` when
/// the player cancelled it or the dialog could not open.
pub fn open_file(
    owner: Option<isize>,
    title: &str,
    filter: &str,
    pattern: &str,
) -> Option<PathBuf> {
    let title: Vec<u16> = title.encode_utf16().chain([0]).collect();
    // Pairs of a name and its patterns, each ended by a NUL, and the list by another.
    let filter: Vec<u16> = filter
        .encode_utf16()
        .chain([0])
        .chain(pattern.encode_utf16())
        .chain([0, 0])
        .collect();
    let mut file = vec![0u16; PATH_UNITS];
    let mut dialog = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner.unwrap_or(0) as HWND,
        lpstrFilter: filter.as_ptr(),
        nFilterIndex: 1,
        lpstrFile: file.as_mut_ptr(),
        nMaxFile: file.len() as u32,
        lpstrTitle: title.as_ptr(),
        Flags: OFN_EXPLORER
            | OFN_FILEMUSTEXIST
            | OFN_PATHMUSTEXIST
            | OFN_HIDEREADONLY
            | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    // SAFETY: every pointer in `dialog` points into a buffer of this function that outlives the
    // call; the title is NUL-terminated, the filter ends with two NULs, and `nMaxFile` is the
    // length of `file`, which the dialog fills with a NUL-terminated path.
    if unsafe { GetOpenFileNameW(&mut dialog) } == 0 {
        return None;
    }
    let end = file.iter().position(|&unit| unit == 0).unwrap_or(file.len());
    (end > 0).then(|| PathBuf::from(OsString::from_wide(&file[..end])))
}
