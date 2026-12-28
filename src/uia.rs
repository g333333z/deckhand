//! Presses a button inside the app in front, found by its name, through
//! Windows accessibility. Used for buttons that have no keyboard shortcut,
//! such as the Claude app's Dictate button.

use windows::core::BSTR;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationElement, IUIAutomationInvokePattern, IUIAutomationTogglePattern,
    TreeScope_Descendants, UIA_ButtonControlTypeId, UIA_InvokePatternId, UIA_TogglePatternId,
};
use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

/// `names` is one or more button names separated by "|", for example
/// "Dictate|Stop dictation". Names match from the start, ignoring case.
/// Earlier names win over later ones ("End call|Talk to Claude" ends a call
/// when there is one, else starts one). Among buttons of the same name, the
/// one nearest the text cursor wins, so the chat you are in gets it.
pub fn press(names: &str) -> bool {
    let wanted: Vec<String> =
        names.split('|').map(|n| n.trim().to_lowercase()).filter(|n| !n.is_empty()).collect();
    if wanted.is_empty() {
        return false;
    }
    unsafe { press_inner(&wanted).unwrap_or(false) }
}

unsafe fn press_inner(wanted: &[String]) -> windows::core::Result<bool> {
    let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
    let window = uia.ElementFromHandle(GetForegroundWindow())?;
    let all = window.FindAll(TreeScope_Descendants, &uia.CreateTrueCondition()?)?;

    // Where the keyboard focus is, to pick between matching buttons.
    let focus = uia.GetFocusedElement().and_then(|f| f.CurrentBoundingRectangle()).ok();
    let focus_at = focus.map(|r| ((r.left + r.right) / 2, (r.top + r.bottom) / 2));

    let mut best: Option<((usize, i64), IUIAutomationElement)> = None;
    for i in 0..all.Length()? {
        let el = all.GetElement(i)?;
        if el.CurrentControlType()? != UIA_ButtonControlTypeId || el.CurrentIsOffscreen()?.as_bool() {
            continue;
        }
        let name: BSTR = el.CurrentName()?;
        let name = name.to_string().to_lowercase();
        let Some(rank) = wanted.iter().position(|w| name.starts_with(w.as_str())) else {
            continue;
        };
        let r = el.CurrentBoundingRectangle()?;
        let distance = match focus_at {
            Some((x, y)) => {
                let (cx, cy) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
                ((cx - x) as i64).pow(2) + ((cy - y) as i64).pow(2)
            }
            None => 0,
        };
        if best.as_ref().map_or(true, |(d, _)| (rank, distance) < *d) {
            best = Some(((rank, distance), el));
        }
    }
    let Some((_, el)) = best else { return Ok(false) };
    if let Ok(toggle) = el.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId) {
        toggle.Toggle()?;
        return Ok(true);
    }
    if let Ok(invoke) = el.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId) {
        invoke.Invoke()?;
        return Ok(true);
    }
    Ok(false)
}
