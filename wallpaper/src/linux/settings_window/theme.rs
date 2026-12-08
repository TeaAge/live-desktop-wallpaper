//! The colours of the window. Light: the Windows 10 system colours and control looks. Dark: the
//! colours of the Windows `theme.rs` and `launcher_colors.rs` (there as 0x00BBGGRR, here as
//! 0x00RRGGBB) and of Windows' `DarkMode_Explorer` / `DarkMode_CFD` controls.

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub dark: bool,
    /// The window (`COLOR_WINDOW`).
    pub window: u32,
    pub text: u32,
    /// Hints (`COLOR_GRAYTEXT`).
    pub gray: u32,
    /// "Running" in the status line.
    pub green: u32,
    pub disabled_text: u32,
    /// `COLOR_HIGHLIGHT`: the frame of a chosen picture.
    pub highlight: u32,

    pub button: u32,
    pub button_border: u32,
    pub button_hover: u32,
    pub button_hover_border: u32,
    pub button_pressed: u32,
    pub button_pressed_border: u32,
    pub button_disabled: u32,
    pub button_disabled_border: u32,
    pub default_border: u32,

    /// Edit fields, list boxes, drop-down lists.
    pub field: u32,
    pub field_border: u32,
    pub field_focus_border: u32,
    pub list_selected: u32,
    pub list_selected_text: u32,

    pub combo: u32,
    pub combo_border: u32,

    pub check_box: u32,
    pub check_box_checked: u32,
    pub check_border: u32,
    pub check_hover_border: u32,
    pub check_mark: u32,

    pub tab: u32,
    pub tab_active: u32,
    pub tab_hover: u32,
    pub tab_border: u32,
    pub tab_active_border: u32,
    pub page: u32,
    pub page_border: u32,

    pub view_border: u32,
    pub group_text: u32,
    pub group_line: u32,
    pub scroll_track: u32,
    pub scroll_thumb: u32,
}

pub const LIGHT: Palette = Palette {
    dark: false,
    window: 0xFFFFFF,
    text: 0x000000,
    gray: 0x6D6D6D,
    green: 0x1E8A50,
    disabled_text: 0x838383,
    highlight: 0x0078D7,
    button: 0xE1E1E1,
    button_border: 0xADADAD,
    button_hover: 0xE5F1FB,
    button_hover_border: 0x0078D7,
    button_pressed: 0xCCE4F7,
    button_pressed_border: 0x005499,
    button_disabled: 0xCCCCCC,
    button_disabled_border: 0xBFBFBF,
    default_border: 0x0078D7,
    field: 0xFFFFFF,
    field_border: 0x7A7A7A,
    field_focus_border: 0x0078D7,
    list_selected: 0x0078D7,
    list_selected_text: 0xFFFFFF,
    combo: 0xE1E1E1,
    combo_border: 0xADADAD,
    check_box: 0xFFFFFF,
    check_box_checked: 0xFFFFFF,
    check_border: 0x333333,
    check_hover_border: 0x0078D7,
    check_mark: 0x000000,
    tab: 0xF0F0F0,
    tab_active: 0xFFFFFF,
    tab_hover: 0xD8EAF9,
    tab_border: 0xD9D9D9,
    tab_active_border: 0xD9D9D9,
    page: 0xFFFFFF,
    page_border: 0xDCDCDC,
    view_border: 0x828790,
    group_text: 0x003399,
    group_line: 0xE2E2E2,
    scroll_track: 0xF0F0F0,
    scroll_thumb: 0xCDCDCD,
};

pub const DARK: Palette = Palette {
    dark: true,
    window: 0x202020,
    text: 0xEEEEEE,
    // Windows paints every static text in the one text colour while dark.
    gray: 0xEEEEEE,
    green: 0xEEEEEE,
    disabled_text: 0x999999,
    highlight: 0x0078D7,
    button: 0x333333,
    button_border: 0x9B9B9B,
    button_hover: 0x454545,
    button_hover_border: 0xBDBDBD,
    button_pressed: 0x666666,
    button_pressed_border: 0xBDBDBD,
    button_disabled: 0x2B2B2B,
    button_disabled_border: 0x555555,
    default_border: 0x0078D7,
    field: 0x303030,
    field_border: 0x656565,
    field_focus_border: 0x6BA6DA,
    list_selected: 0x1E436A,
    list_selected_text: 0xEEEEEE,
    combo: 0x303030,
    combo_border: 0x656565,
    check_box: 0x303030,
    check_box_checked: 0x1E436A,
    check_border: 0x656565,
    check_hover_border: 0x6BA6DA,
    check_mark: 0xEEEEEE,
    tab: 0x303030,
    tab_active: 0x444444,
    tab_hover: 0x3A3A3A,
    tab_border: 0x535353,
    tab_active_border: 0x656565,
    page: 0x202020,
    page_border: 0x656565,
    view_border: 0x656565,
    group_text: 0xEEEEEE,
    group_line: 0x4D4D4D,
    scroll_track: 0x171717,
    scroll_thumb: 0x4D4D4D,
};

pub fn palette(dark: bool) -> &'static Palette {
    if dark {
        &DARK
    } else {
        &LIGHT
    }
}

/// Whether the window is dark: the `design` setting, 0 follows the desktop. High contrast
/// always wins over a dark preference (as on Windows).
pub fn is_dark(design: u32, system_dark: bool, high_contrast: bool) -> bool {
    !high_contrast
        && match design {
            1 => false,
            2 => true,
            _ => system_dark,
        }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_design_setting_overrides_the_desktop() {
        assert!(is_dark(0, true, false) && !is_dark(0, false, false));
        assert!(!is_dark(1, true, false) && is_dark(2, false, false));
        assert!(!is_dark(2, true, true));
    }
}
