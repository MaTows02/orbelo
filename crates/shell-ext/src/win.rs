use install::modern::{self, MenuFile, CLSID_U128, MENU_FILE};
use install::MenuNode;
use std::cell::{Cell, RefCell};
use std::ffi::{c_void, OsString};
use std::os::windows::ffi::OsStringExt;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::SystemTime;
use windows::core::{
    implement, IUnknown, Interface, Ref, Result, BOOL, GUID, HRESULT, HSTRING, PWSTR,
};
use windows::Win32::Foundation::{
    CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, E_NOTIMPL, E_POINTER, HMODULE, S_FALSE, S_OK,
};
use windows::Win32::System::Com::{CoTaskMemFree, IBindCtx, IClassFactory, IClassFactory_Impl};
use windows::Win32::System::LibraryLoader::{
    GetModuleFileNameW, GetModuleHandleExW, GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS,
    GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
};
use windows::Win32::System::SystemServices::{SFGAO_FOLDER, SFGAO_STREAM};
use windows::Win32::UI::Shell::{
    IEnumExplorerCommand, IEnumExplorerCommand_Impl, IExplorerCommand, IExplorerCommand_Impl,
    IShellItemArray, SHStrDupW, ECF_DEFAULT, ECF_HASSUBCOMMANDS, ECF_SEPARATORBEFORE, ECS_ENABLED,
    ECS_HIDDEN, SIGDN_FILESYSPATH,
};

const CLSID: GUID = GUID::from_u128(CLSID_U128);
/// Au-delà, la sélection n'est pas lue (le menu reste masqué) : garde-fou
/// pour que l'ouverture du menu reste instantanée.
const MAX_ITEMS: u32 = 20_000;

static ANCHOR: u8 = 0;

/// Dossier de cette DLL (celui d'`orbelo.exe`).
fn dir() -> Option<PathBuf> {
    // SAFETY: adresse d'une donnée statique de ce module ; tampon local.
    unsafe {
        let mut m = HMODULE::default();
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            windows::core::PCWSTR(&ANCHOR as *const u8 as *const u16),
            &mut m,
        )
        .ok()?;
        let mut buf = vec![0u16; 1024];
        loop {
            let n = GetModuleFileNameW(Some(m), &mut buf) as usize;
            if n == 0 {
                return None;
            }
            if n < buf.len() {
                let p = PathBuf::from(OsString::from_wide(&buf[..n]));
                return p.parent().map(PathBuf::from);
            }
            if buf.len() >= 32_768 {
                return None;
            }
            buf.resize(buf.len() * 2, 0);
        }
    }
}

/// Fichier des menus, relu seulement s'il a changé.
fn menus() -> Option<Arc<MenuFile>> {
    type Cache = Option<(PathBuf, SystemTime, u64, Arc<MenuFile>)>;
    static CACHE: Mutex<Cache> = Mutex::new(None);
    let path = dir()?.join(MENU_FILE);
    let meta = std::fs::metadata(&path).ok()?;
    let stamp = (meta.modified().ok()?, meta.len());
    let mut cache = CACHE.lock().ok()?;
    if let Some((p, t, l, f)) = cache.as_ref() {
        if *p == path && (*t, *l) == stamp {
            return Some(f.clone());
        }
    }
    let file = Arc::new(MenuFile::parse(&std::fs::read_to_string(&path).ok()?)?);
    *cache = Some((path, stamp.0, stamp.1, file.clone()));
    Some(file)
}

fn co_str(s: &str) -> Result<PWSTR> {
    // SAFETY: chaîne HSTRING valide ; la copie est allouée par CoTaskMemAlloc
    // et libérée par l'appelant (contrat d'IExplorerCommand).
    unsafe { SHStrDupW(&HSTRING::from(s)) }
}

/// Chemins des éléments sélectionnés et indicateur « dossier ». `None` si un
/// élément n'a pas de chemin de fichier (élément virtuel).
fn selection(items: &IShellItemArray) -> Option<Vec<(PathBuf, bool)>> {
    // SAFETY: appels COM sur un tableau fourni par l'Explorateur ; chaque
    // chaîne obtenue est libérée par CoTaskMemFree après copie.
    unsafe {
        let n = items.GetCount().ok()?;
        if n == 0 || n > MAX_ITEMS {
            return None;
        }
        let mut out = Vec::with_capacity(n as usize);
        for i in 0..n {
            let item = items.GetItemAt(i).ok()?;
            let name = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
            let path = PathBuf::from(OsString::from_wide(name.as_wide()));
            CoTaskMemFree(Some(name.0 as *const c_void));
            // Un .zip est à la fois « dossier » et « flux » pour le Shell :
            // seul un dossier sans flux est un vrai dossier.
            let attrs = item
                .GetAttributes(SFGAO_FOLDER | SFGAO_STREAM)
                .unwrap_or_default();
            let is_dir = attrs.0 & SFGAO_FOLDER.0 != 0 && attrs.0 & SFGAO_STREAM.0 == 0;
            out.push((path, is_dir));
        }
        Some(out)
    }
}

/// Commande racine « Orbelo ».
#[implement(IExplorerCommand)]
struct Root {
    /// Sous-menu calculé par GetState pour la sélection en cours.
    menu: RefCell<Vec<MenuNode>>,
}

impl IExplorerCommand_Impl for Root_Impl {
    fn GetTitle(&self, _: Ref<IShellItemArray>) -> Result<PWSTR> {
        co_str(install::PRODUCT)
    }

    fn GetIcon(&self, _: Ref<IShellItemArray>) -> Result<PWSTR> {
        let d = dir().ok_or_else(|| windows::core::Error::from(E_NOTIMPL))?;
        co_str(&format!("{},0", d.join(install::EXE).display()))
    }

    fn GetToolTip(&self, _: Ref<IShellItemArray>) -> Result<PWSTR> {
        Err(E_NOTIMPL.into())
    }

    fn GetCanonicalName(&self) -> Result<GUID> {
        Ok(CLSID)
    }

    fn GetState(&self, items: Ref<IShellItemArray>, _slow: BOOL) -> Result<u32> {
        let menu = (|| {
            let sel = selection(items.as_ref()?)?;
            let keys: Vec<String> = sel.iter().map(|(p, d)| modern::menu_key(p, *d)).collect();
            Some(menus()?.menu_for(&keys))
        })()
        .unwrap_or_default();
        let hidden = menu.is_empty();
        *self.menu.borrow_mut() = menu;
        Ok(if hidden { ECS_HIDDEN.0 } else { ECS_ENABLED.0 } as u32)
    }

    fn Invoke(&self, _: Ref<IShellItemArray>, _: Ref<IBindCtx>) -> Result<()> {
        Ok(())
    }

    fn GetFlags(&self) -> Result<u32> {
        Ok(ECF_HASSUBCOMMANDS.0 as u32)
    }

    fn EnumSubCommands(&self) -> Result<IEnumExplorerCommand> {
        Ok(Enum::new(&self.menu.borrow()).into())
    }
}

/// Élément du sous-menu : commande ou sous-menu « Convertir en ».
#[implement(IExplorerCommand)]
struct Node {
    node: MenuNode,
}

impl IExplorerCommand_Impl for Node_Impl {
    fn GetTitle(&self, _: Ref<IShellItemArray>) -> Result<PWSTR> {
        match &self.node {
            MenuNode::Item { label, .. } | MenuNode::Sub { label, .. } => co_str(label),
        }
    }

    fn GetIcon(&self, _: Ref<IShellItemArray>) -> Result<PWSTR> {
        Err(E_NOTIMPL.into())
    }

    fn GetToolTip(&self, _: Ref<IShellItemArray>) -> Result<PWSTR> {
        Err(E_NOTIMPL.into())
    }

    fn GetCanonicalName(&self) -> Result<GUID> {
        Err(E_NOTIMPL.into())
    }

    fn GetState(&self, _: Ref<IShellItemArray>, _slow: BOOL) -> Result<u32> {
        Ok(ECS_ENABLED.0 as u32)
    }

    fn Invoke(&self, items: Ref<IShellItemArray>, _: Ref<IBindCtx>) -> Result<()> {
        let MenuNode::Item { action, .. } = &self.node else {
            return Ok(());
        };
        let exe = dir()
            .map(|d| d.join(install::EXE))
            .ok_or_else(|| windows::core::Error::from(E_POINTER))?;
        let files: Vec<String> = items
            .as_ref()
            .and_then(selection)
            .unwrap_or_default()
            .into_iter()
            .map(|(p, _)| p.to_string_lossy().into_owned())
            .collect();
        for args in modern::run_arguments(&exe, action, &files) {
            let mut cmd = std::process::Command::new(&exe);
            cmd.raw_arg(args);
            if let Some(d) = exe.parent() {
                cmd.current_dir(d);
            }
            cmd.spawn()
                .map_err(|e| windows::core::Error::new(E_POINTER, e.to_string()))?;
        }
        Ok(())
    }

    fn GetFlags(&self) -> Result<u32> {
        let (sub, sep) = match &self.node {
            MenuNode::Item {
                separator_before, ..
            } => (false, *separator_before),
            MenuNode::Sub {
                separator_before, ..
            } => (true, *separator_before),
        };
        let mut f = ECF_DEFAULT.0;
        if sub {
            f |= ECF_HASSUBCOMMANDS.0;
        }
        if sep {
            f |= ECF_SEPARATORBEFORE.0;
        }
        Ok(f as u32)
    }

    fn EnumSubCommands(&self) -> Result<IEnumExplorerCommand> {
        match &self.node {
            MenuNode::Sub { items, .. } => Ok(Enum::new(items).into()),
            MenuNode::Item { .. } => Err(E_NOTIMPL.into()),
        }
    }
}

/// Énumération des commandes d'un niveau de menu.
#[implement(IEnumExplorerCommand)]
struct Enum {
    items: Vec<IExplorerCommand>,
    pos: Cell<usize>,
}

impl Enum {
    fn new(nodes: &[MenuNode]) -> Enum {
        Enum {
            items: nodes
                .iter()
                .map(|n| Node { node: n.clone() }.into())
                .collect(),
            pos: Cell::new(0),
        }
    }
}

impl IEnumExplorerCommand_Impl for Enum_Impl {
    fn Next(&self, celt: u32, out: *mut Option<IExplorerCommand>, fetched: *mut u32) -> HRESULT {
        if out.is_null() {
            return E_POINTER;
        }
        let mut n = 0usize;
        while n < celt as usize {
            let Some(c) = self.items.get(self.pos.get()) else {
                break;
            };
            // SAFETY: l'appelant fournit un tableau d'au moins `celt` éléments.
            unsafe { out.add(n).write(Some(c.clone())) };
            n += 1;
            self.pos.set(self.pos.get() + 1);
        }
        if !fetched.is_null() {
            // SAFETY: pointeur non nul fourni par l'appelant.
            unsafe { *fetched = n as u32 };
        }
        if n == celt as usize {
            S_OK
        } else {
            S_FALSE
        }
    }

    fn Skip(&self, celt: u32) -> Result<()> {
        let p = (self.pos.get() + celt as usize).min(self.items.len());
        self.pos.set(p);
        Ok(())
    }

    fn Reset(&self) -> Result<()> {
        self.pos.set(0);
        Ok(())
    }

    fn Clone(&self) -> Result<IEnumExplorerCommand> {
        Ok(Enum {
            items: self.items.clone(),
            pos: Cell::new(self.pos.get()),
        }
        .into())
    }
}

#[implement(IClassFactory)]
struct Factory;

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(
        &self,
        outer: Ref<IUnknown>,
        riid: *const GUID,
        ppv: *mut *mut c_void,
    ) -> Result<()> {
        if ppv.is_null() || riid.is_null() {
            return Err(E_POINTER.into());
        }
        // SAFETY: pointeurs vérifiés non nuls, fournis par COM.
        unsafe {
            *ppv = std::ptr::null_mut();
            if !outer.is_null() {
                return Err(CLASS_E_NOAGGREGATION.into());
            }
            let cmd: IExplorerCommand = Root {
                menu: RefCell::new(Vec::new()),
            }
            .into();
            cmd.query(riid, ppv).ok()
        }
    }

    fn LockServer(&self, _lock: BOOL) -> Result<()> {
        Ok(())
    }
}

/// Point d'entrée COM : fabrique de la commande « Orbelo ».
///
/// # Safety
/// Appelé par COM avec des pointeurs valides (ou nuls, vérifiés).
#[no_mangle]
pub unsafe extern "system" fn DllGetClassObject(
    clsid: *const GUID,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    if clsid.is_null() || riid.is_null() || ppv.is_null() {
        return E_POINTER;
    }
    // SAFETY: pointeurs vérifiés non nuls.
    unsafe {
        *ppv = std::ptr::null_mut();
        if *clsid != CLSID {
            return CLASS_E_CLASSNOTAVAILABLE;
        }
        let factory: IClassFactory = Factory.into();
        factory.query(riid, ppv)
    }
}

/// La DLL reste chargée tant que son processus de substitution vit : plus
/// simple et sûr qu'un comptage des objets.
#[no_mangle]
pub extern "system" fn DllCanUnloadNow() -> HRESULT {
    S_FALSE
}
