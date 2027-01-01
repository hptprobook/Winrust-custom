//! The panel is one drawn picture; Narrator and other UI Automation clients read it through this tree:
//! one element for each word, button and switch on it. Providers are called on any thread, so they read
//! a copy published by the panel and act by posting a message back to it.
#![allow(non_upper_case_globals)] // UI Automation names its constants this way
use std::{collections::HashMap, sync::Mutex};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, RECT, WPARAM},
        System::{Com::SAFEARRAY, Ole::{SafeArrayCreateVector, SafeArrayPutElement}, Variant::{VARIANT, VT_I4}},
        UI::{Accessibility::*, WindowsAndMessaging::{GetWindowRect, PostMessageW}},
    },
    core::{BOOL, BSTR, Error, IUnknown, Interface, PCWSTR, Result, implement},
};

/// "Press the element `wparam` of tree `lparam`".
pub const INVOKE: u32 = windows_sys::Win32::UI::WindowsAndMessaging::WM_APP + 60;
/// "Set the slider of tree `lparam`": `wparam` is the element, and the value in its upper half.
pub const SLIDE: u32 = INVOKE + 1;

#[derive(Clone, PartialEq)]
pub struct Node {
    pub name: String,
    pub role: Role,
    /// Pixels from the window's corner: left, top, width, height.
    pub rect: [f64; 4],
    pub focus: bool,
    /// What is typed in a box; empty for everything else.
    pub value: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Text,
    Button,
    Tab,
    Input,
    Toggle(bool),
    Slider { value: u8, max: u8 },
}

#[derive(Default)]
struct Tree {
    /// Changes when other things are on the window, so that a late press does nothing.
    generation: isize,
    nodes: Vec<Node>,
}

static TREES: Mutex<Option<HashMap<isize, Tree>>> = Mutex::new(None);

fn read<T>(hwnd: isize, f: impl FnOnce(&Tree) -> T) -> Option<T> {
    let trees = TREES.lock().unwrap_or_else(|e| e.into_inner());
    trees.as_ref()?.get(&hwnd).map(f)
}

/// The window's corner on the screen, asked for each time because the window can be dragged.
fn corner(hwnd: isize) -> (f64, f64) {
    let mut r = RECT::default();
    // SAFETY: fills the local rectangle, from any thread
    let _ = unsafe { GetWindowRect(HWND(hwnd as _), &mut r) };
    (f64::from(r.left), f64::from(r.top))
}

/// Whether a press belongs to what is on the window now.
pub fn current(hwnd: isize, generation: isize) -> bool {
    read(hwnd, |t| t.generation == generation) == Some(true)
}

/// The window's content as it is now; tells listeners what moved.
pub fn publish(hwnd: isize, nodes: Vec<Node>) {
    let (changed, moved) = {
        let mut trees = TREES.lock().unwrap_or_else(|e| e.into_inner());
        let tree = trees.get_or_insert_default().entry(hwnd).or_default();
        if tree.nodes == nodes {
            return;
        }
        // a switch or slider that moved is the same element
        let kind = |r: Role| std::mem::discriminant(&r);
        let changed = tree.nodes.len() != nodes.len() || tree.nodes.iter().zip(&nodes).any(|(a, b)| a.name != b.name || kind(a.role) != kind(b.role));
        let focused = |n: &[Node]| n.iter().position(|n| n.focus);
        let moved = focused(&nodes).filter(|&i| focused(&tree.nodes) != Some(i) || changed);
        tree.generation += changed as isize;
        tree.nodes = nodes;
        (changed, moved)
    };
    // SAFETY: plain calls; the providers outlive them through their own reference counts
    unsafe {
        if !UiaClientsAreListening().as_bool() {
            return;
        }
        if changed {
            let root: IRawElementProviderSimple = Root(hwnd).into();
            let _ = UiaRaiseStructureChangedEvent(&root, StructureChangeType_ChildrenInvalidated, std::ptr::null_mut(), 0);
        }
        if let Some(index) = moved {
            let element: IRawElementProviderSimple = Element(hwnd, index).into();
            let _ = UiaRaiseAutomationEvent(&element, UIA_AutomationFocusChangedEventId);
        }
    }
}

/// The answer to `WM_GETOBJECT`, or `None` when it asks for something else.
pub fn object(hwnd: isize, wparam: usize, lparam: isize) -> Option<isize> {
    if lparam as i32 != UiaRootObjectId {
        return None;
    }
    let root: IRawElementProviderSimple = Root(hwnd).into();
    // SAFETY: called on the window's thread with the message's own parameters
    Some(unsafe { UiaReturnRawElementProvider(HWND(hwnd as _), WPARAM(wparam), LPARAM(lparam), &root) }.0)
}

/// The window is going: release what UI Automation holds.
pub fn forget(hwnd: isize) {
    if let Some(trees) = TREES.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        trees.remove(&hwnd);
    }
    // SAFETY: the documented way to disconnect a window's providers
    unsafe {
        let _ = UiaReturnRawElementProvider(HWND(hwnd as _), WPARAM(0), LPARAM(0), None::<&IRawElementProviderSimple>);
    }
}

#[implement(IRawElementProviderSimple, IRawElementProviderFragment, IRawElementProviderFragmentRoot)]
struct Root(isize);

#[implement(IRawElementProviderSimple, IRawElementProviderFragment, IInvokeProvider, IToggleProvider, IRangeValueProvider, IValueProvider)]
struct Element(isize, usize);

fn element(hwnd: isize, index: usize) -> IRawElementProviderFragment {
    Element(hwnd, index).into()
}

impl IRawElementProviderSimple_Impl for Root_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(ProviderOptions_ServerSideProvider)
    }
    fn GetPatternProvider(&self, _: UIA_PATTERN_ID) -> Result<IUnknown> {
        Err(Error::empty())
    }
    fn GetPropertyValue(&self, id: UIA_PROPERTY_ID) -> Result<VARIANT> {
        Ok(match id {
            UIA_NamePropertyId => VARIANT::from(BSTR::from("WinApril")),
            _ => VARIANT::default(),
        })
    }
    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        // SAFETY: the handle is only a number to the call
        unsafe { UiaHostProviderFromHwnd(HWND(self.0 as _)) }
    }
}

impl IRawElementProviderFragment_Impl for Root_Impl {
    fn Navigate(&self, direction: NavigateDirection) -> Result<IRawElementProviderFragment> {
        let count = read(self.0, |t| t.nodes.len()).unwrap_or(0);
        match direction {
            NavigateDirection_FirstChild if count > 0 => Ok(element(self.0, 0)),
            NavigateDirection_LastChild if count > 0 => Ok(element(self.0, count - 1)),
            _ => Err(Error::empty()),
        }
    }
    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        Ok(std::ptr::null_mut())
    }
    fn BoundingRectangle(&self) -> Result<UiaRect> {
        // the host provider knows the window's own
        Ok(UiaRect::default())
    }
    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        Ok(std::ptr::null_mut())
    }
    fn SetFocus(&self) -> Result<()> {
        Ok(())
    }
    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        Ok(Root(self.0).into())
    }
}

impl IRawElementProviderFragmentRoot_Impl for Root_Impl {
    fn ElementProviderFromPoint(&self, x: f64, y: f64) -> Result<IRawElementProviderFragment> {
        // the last one drawn lies on top
        let (left, top) = corner(self.0);
        let (x, y) = (x - left, y - top);
        let inside = |n: &Node| x >= n.rect[0] && x < n.rect[0] + n.rect[2] && y >= n.rect[1] && y < n.rect[1] + n.rect[3];
        read(self.0, |t| t.nodes.iter().rposition(inside)).flatten().map(|i| element(self.0, i)).ok_or_else(Error::empty)
    }
    fn GetFocus(&self) -> Result<IRawElementProviderFragment> {
        read(self.0, |t| t.nodes.iter().position(|n| n.focus)).flatten().map(|i| element(self.0, i)).ok_or_else(Error::empty)
    }
}

impl Element_Impl {
    fn node(&self) -> Result<Node> {
        read(self.0, |t| t.nodes.get(self.1).cloned()).flatten().ok_or_else(Error::empty)
    }
}

impl IRawElementProviderSimple_Impl for Element_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(ProviderOptions_ServerSideProvider)
    }
    fn GetPatternProvider(&self, id: UIA_PATTERN_ID) -> Result<IUnknown> {
        let element = || Element(self.0, self.1);
        match (id, self.node()?.role) {
            (UIA_InvokePatternId, Role::Button | Role::Tab) => IInvokeProvider::from(element()).cast(),
            (UIA_TogglePatternId, Role::Toggle(_)) => IToggleProvider::from(element()).cast(),
            (UIA_RangeValuePatternId, Role::Slider { .. }) => IRangeValueProvider::from(element()).cast(),
            (UIA_ValuePatternId, Role::Input) => IValueProvider::from(element()).cast(),
            _ => Err(Error::empty()),
        }
    }
    fn GetPropertyValue(&self, id: UIA_PROPERTY_ID) -> Result<VARIANT> {
        let node = self.node()?;
        let actionable = node.role != Role::Text;
        Ok(match id {
            UIA_NamePropertyId => VARIANT::from(BSTR::from(node.name.as_str())),
            UIA_ControlTypePropertyId => VARIANT::from(match node.role {
                Role::Text => UIA_TextControlTypeId,
                Role::Button => UIA_ButtonControlTypeId,
                Role::Tab => UIA_TabItemControlTypeId,
                Role::Input => UIA_EditControlTypeId,
                Role::Toggle(_) => UIA_CheckBoxControlTypeId,
                Role::Slider { .. } => UIA_SliderControlTypeId,
            }.0),
            UIA_IsKeyboardFocusablePropertyId | UIA_IsEnabledPropertyId => VARIANT::from(actionable || id == UIA_IsEnabledPropertyId),
            UIA_HasKeyboardFocusPropertyId => VARIANT::from(node.focus),
            UIA_IsControlElementPropertyId | UIA_IsContentElementPropertyId => VARIANT::from(true),
            _ => VARIANT::default(),
        })
    }
    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        Err(Error::empty())
    }
}

impl IRawElementProviderFragment_Impl for Element_Impl {
    fn Navigate(&self, direction: NavigateDirection) -> Result<IRawElementProviderFragment> {
        let count = read(self.0, |t| t.nodes.len()).unwrap_or(0);
        match direction {
            NavigateDirection_Parent => Ok(Root(self.0).into()),
            NavigateDirection_NextSibling if self.1 + 1 < count => Ok(element(self.0, self.1 + 1)),
            NavigateDirection_PreviousSibling if self.1 > 0 => Ok(element(self.0, self.1 - 1)),
            _ => Err(Error::empty()),
        }
    }
    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        // SAFETY: a new two-number array, owned by the caller from here
        unsafe {
            let array = SafeArrayCreateVector(VT_I4, 0, 2);
            if array.is_null() {
                return Err(Error::empty());
            }
            for (at, value) in [UiaAppendRuntimeId as i32, self.1 as i32 + 1].into_iter().enumerate() {
                SafeArrayPutElement(array, &(at as i32), (&raw const value).cast())?;
            }
            Ok(array)
        }
    }
    fn BoundingRectangle(&self) -> Result<UiaRect> {
        let [left, top, width, height] = self.node()?.rect;
        let (x, y) = corner(self.0);
        Ok(UiaRect { left: x + left, top: y + top, width, height })
    }
    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        Ok(std::ptr::null_mut())
    }
    fn SetFocus(&self) -> Result<()> {
        Ok(())
    }
    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        Ok(Root(self.0).into())
    }
}

impl IInvokeProvider_Impl for Element_Impl {
    fn Invoke(&self) -> Result<()> {
        let generation = read(self.0, |t| t.generation).ok_or_else(Error::empty)?;
        // SAFETY: a posted message carries only numbers
        unsafe { PostMessageW(Some(HWND(self.0 as _)), INVOKE, WPARAM(self.1), LPARAM(generation)) }
    }
}

impl IToggleProvider_Impl for Element_Impl {
    fn Toggle(&self) -> Result<()> {
        IInvokeProvider_Impl::Invoke(self)
    }
    fn ToggleState(&self) -> Result<ToggleState> {
        Ok(if self.node()?.role == Role::Toggle(true) { ToggleState_On } else { ToggleState_Off })
    }
}

impl Element_Impl {
    fn slider(&self) -> Result<(u8, u8)> {
        match self.node()?.role {
            Role::Slider { value, max } => Ok((value, max)),
            _ => Err(Error::empty()),
        }
    }
}

impl IRangeValueProvider_Impl for Element_Impl {
    fn SetValue(&self, value: f64) -> Result<()> {
        let max = self.slider()?.1;
        let value = value.round().clamp(0.0, f64::from(max)) as usize;
        let generation = read(self.0, |t| t.generation).ok_or_else(Error::empty)?;
        // SAFETY: a posted message carries only numbers
        unsafe { PostMessageW(Some(HWND(self.0 as _)), SLIDE, WPARAM(self.1 | value << 16), LPARAM(generation)) }
    }
    fn Value(&self) -> Result<f64> {
        Ok(f64::from(self.slider()?.0))
    }
    fn IsReadOnly(&self) -> Result<BOOL> {
        Ok(false.into())
    }
    fn Maximum(&self) -> Result<f64> {
        Ok(f64::from(self.slider()?.1))
    }
    fn Minimum(&self) -> Result<f64> {
        Ok(0.0)
    }
    fn LargeChange(&self) -> Result<f64> {
        Ok(5.0)
    }
    fn SmallChange(&self) -> Result<f64> {
        Ok(1.0)
    }
}

/// The box is read here; typing goes through the window's own keyboard.
impl IValueProvider_Impl for Element_Impl {
    fn SetValue(&self, _: &PCWSTR) -> Result<()> {
        Err(Error::empty())
    }
    fn Value(&self) -> Result<BSTR> {
        Ok(BSTR::from(self.node()?.value.as_str()))
    }
    fn IsReadOnly(&self) -> Result<BOOL> {
        Ok(true.into())
    }
}
