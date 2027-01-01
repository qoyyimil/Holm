//! Drag files into the shelf and out of it.

use crate::with_app;
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use windows::core::{implement, Ref, Result, BOOL, HRESULT, HSTRING};
use windows::Win32::Foundation::{DRAGDROP_S_CANCEL, DRAGDROP_S_DROP, DRAGDROP_S_USEDEFAULTCURSORS, HWND, POINTL, S_OK};
use windows::Win32::System::Com::{IDataObject, DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL};
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::{MK_LBUTTON, MK_RBUTTON, MODIFIERKEYS_FLAGS};
use windows::Win32::UI::Shell::*;

#[implement(IDropTarget)]
struct Target {
    /// What is being dragged holds files, and doesn't come from this shelf itself.
    ok: std::cell::Cell<bool>,
}

pub fn listen(hwnd: HWND) {
    let t: IDropTarget = Target { ok: false.into() }.into();
    let _ = unsafe { RegisterDragDrop(hwnd, &t) };
}

const FILES: FORMATETC =
    FORMATETC { cfFormat: CF_HDROP.0, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 };

fn answer(effect: *mut DROPEFFECT, ok: bool) {
    // SAFETY: OLE always gives a valid pointer for the duration of this call.
    unsafe {
        // The shelf only notes the location, so the original file must not be moved.
        let allowed = *effect;
        *effect = [DROPEFFECT_LINK, DROPEFFECT_COPY].into_iter().find(|e| ok && allowed.contains(*e)).unwrap_or(DROPEFFECT_NONE);
    }
}

impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(&self, data: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, _: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        let files = data.ok().is_ok_and(|d| unsafe { d.QueryGetData(&FILES) } == S_OK);
        let mut ok = false;
        with_app(|a| ok = files && a.drag_over(true));
        self.ok.set(ok);
        answer(effect, ok);
        Ok(())
    }

    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, _: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        answer(effect, self.ok.get());
        Ok(())
    }

    fn DragLeave(&self) -> Result<()> {
        with_app(|a| {
            a.drag_over(false);
        });
        Ok(())
    }

    fn Drop(&self, data: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, _: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        answer(effect, self.ok.get());
        let list = if self.ok.get() { files(data.ok()?)? } else { Vec::new() };
        with_app(|a| a.dropped(list));
        Ok(())
    }
}

fn files(data: &IDataObject) -> Result<Vec<PathBuf>> {
    unsafe {
        let mut medium = data.GetData(&FILES)?;
        let drop = HDROP(medium.u.hGlobal.0);
        let n = DragQueryFileW(drop, u32::MAX, None);
        let list = (0..n)
            .map(|i| {
                let mut buf = vec![0u16; DragQueryFileW(drop, i, None) as usize + 1];
                let len = DragQueryFileW(drop, i, Some(&mut buf)) as usize;
                PathBuf::from(std::ffi::OsString::from_wide(&buf[..len]))
            })
            .collect();
        ReleaseStgMedium(&mut medium);
        Ok(list)
    }
}

#[implement(IDropSource)]
struct Source;

impl IDropSource_Impl for Source_Impl {
    fn QueryContinueDrag(&self, escape: BOOL, keys: MODIFIERKEYS_FLAGS) -> HRESULT {
        match escape.as_bool() {
            true => DRAGDROP_S_CANCEL,
            false if keys.0 & (MK_LBUTTON.0 | MK_RBUTTON.0) == 0 => DRAGDROP_S_DROP,
            false => S_OK,
        }
    }
    fn GiveFeedback(&self, _: DROPEFFECT) -> HRESULT {
        DRAGDROP_S_USEDEFAULTCURSORS
    }
}

/// Drag files out to another window. Waits until they are dropped.
pub fn drag_out(hwnd: HWND, path: &Path) -> Result<()> {
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path), None)?;
        let data: IDataObject = item.BindToHandler(None, &BHID_DataObject)?;
        let source: IDropSource = Source.into();
        SHDoDragDrop(Some(hwnd), &data, &source, DROPEFFECT_COPY | DROPEFFECT_LINK)?;
    }
    Ok(())
}
