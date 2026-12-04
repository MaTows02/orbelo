//! Cible de dépôt OLE de la fenêtre du menu.
//!
//! Pendant un glisser-déposer, la boucle DoDragDrop de l'Explorateur cherche à
//! chaque mouvement (et périodiquement) la fenêtre sous le curseur et appelle
//! son IDropTarget, via COM inter-processus. En faisant apparaître notre
//! fenêtre sous le curseur au moment où Maj est enfoncée, nous devenons la
//! cible : DragEnter nous remet l'IDataObject de l'Explorateur, qui contient
//! la liste réelle des fichiers (CF_HDROP). C'est le mécanisme documenté de
//! Windows : ni injection, ni hook, ni lecture de la mémoire de l'Explorateur.
//!
//! Règle de réentrance : les appels COM sortants (GetData vers l'Explorateur,
//! assistant d'image de glisser) peuvent pomper des messages ; ils sont donc
//! faits hors de tout emprunt de l'état de l'application.

use crate::app;
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use windows::core::{implement, Ref, Result};
use windows::Win32::Foundation::{POINT, POINTL};
use windows::Win32::System::Com::{IDataObject, DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL};
use windows::Win32::System::Ole::{
    IDropTarget, IDropTarget_Impl, ReleaseStgMedium, CF_HDROP, DROPEFFECT, DROPEFFECT_COPY,
    DROPEFFECT_LINK, DROPEFFECT_NONE,
};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};

/// Garde-fou contre les sélections démesurées (la liste reste en mémoire le
/// temps de l'interaction).
const MAX_FILES: u32 = 100_000;

#[implement(IDropTarget)]
pub struct DropTarget;

/// Lit la liste des fichiers (CF_HDROP) d'un objet de données.
/// Les éléments virtuels (contenu d'un ZIP, téléphone MTP…) n'exposent pas
/// CF_HDROP : ils sont ignorés dans ce prototype.
pub fn hdrop_paths(obj: &IDataObject) -> Option<Vec<PathBuf>> {
    let fmt = FORMATETC {
        cfFormat: CF_HDROP.0,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    };
    // SAFETY: FORMATETC valide ; le STGMEDIUM obtenu est libéré par
    // ReleaseStgMedium dans tous les cas après lecture.
    unsafe {
        let mut medium = obj.GetData(&fmt).ok()?;
        let hdrop = HDROP(medium.u.hGlobal.0);
        let n = DragQueryFileW(hdrop, u32::MAX, None).min(MAX_FILES);
        let mut out = Vec::with_capacity(n as usize);
        let mut buf: Vec<u16> = Vec::new();
        for i in 0..n {
            let len = DragQueryFileW(hdrop, i, None) as usize;
            if len == 0 {
                continue;
            }
            buf.clear();
            buf.resize(len + 1, 0);
            let got = DragQueryFileW(hdrop, i, Some(&mut buf)) as usize;
            // Conversion exacte UTF-16 → OsString (préserve tout nom Windows valide).
            out.push(PathBuf::from(OsString::from_wide(&buf[..got.min(len)])));
        }
        ReleaseStgMedium(&mut medium);
        Some(out)
    }
}

/// Effet renvoyé à la source : jamais DROPEFFECT_MOVE, pour que l'Explorateur
/// ne supprime en aucun cas les originaux (Maj signifie « déplacer » pour lui).
pub fn safe_effect(allowed: DROPEFFECT, active: bool) -> DROPEFFECT {
    if !active {
        DROPEFFECT_NONE
    } else if allowed.0 & DROPEFFECT_COPY.0 != 0 {
        DROPEFFECT_COPY
    } else if allowed.0 & DROPEFFECT_LINK.0 != 0 {
        DROPEFFECT_LINK
    } else {
        DROPEFFECT_NONE
    }
}

fn pt(p: &POINTL) -> POINT {
    POINT { x: p.x, y: p.y }
}

impl IDropTarget_Impl for DropTarget_Impl {
    fn DragEnter(
        &self,
        data: Ref<IDataObject>,
        keys: MODIFIERKEYS_FLAGS,
        p: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        let t_enter = crate::sys::now();
        let obj = data.ok()?;
        // Appel sortant vers l'Explorateur : hors emprunt de l'état.
        let files = hdrop_paths(obj);
        // SAFETY: `effect` est fourni par OLE et valide pendant l'appel.
        let allowed = unsafe { *effect };
        let active = app::on_drag_enter(files, keys, pt(p), t_enter);
        let out = safe_effect(allowed, active);
        app::helper_enter(obj, pt(p), out);
        // SAFETY: idem.
        unsafe { *effect = out };
        Ok(())
    }

    fn DragOver(
        &self,
        keys: MODIFIERKEYS_FLAGS,
        p: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        // SAFETY: pointeur fourni par OLE, valide pendant l'appel.
        let allowed = unsafe { *effect };
        let active = app::on_drag_over(keys, pt(p));
        let out = safe_effect(allowed, active);
        app::helper_over(pt(p), out);
        // SAFETY: idem.
        unsafe { *effect = out };
        Ok(())
    }

    fn DragLeave(&self) -> Result<()> {
        app::helper_leave();
        app::on_drag_leave();
        Ok(())
    }

    fn Drop(
        &self,
        data: Ref<IDataObject>,
        keys: MODIFIERKEYS_FLAGS,
        p: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        // SAFETY: pointeur fourni par OLE, valide pendant l'appel.
        let allowed = unsafe { *effect };
        let active = app::on_drop(keys, pt(p));
        let out = safe_effect(allowed, active);
        if let Ok(obj) = data.ok() {
            app::helper_drop(obj, pt(p), out);
        }
        // SAFETY: idem.
        unsafe { *effect = out };
        Ok(())
    }
}
