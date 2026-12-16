//! Packaging and permission contracts; the native launch needs a Mac.
#[test]
fn arkies_is_a_menu_bar_app_without_a_dock_icon() {
    let plist = include_str!("../macos/Info.plist");
    assert!(plist.contains("<key>LSUIElement</key><true/>"));
    assert!(!plist.contains("LSBackgroundOnly"));
    assert!(!include_str!("../src/macos.rs").contains("setActivationPolicy:"));
}

#[test]
fn our_own_icon_is_checked_before_anything_is_hidden() {
    let source = include_str!("../src/macos.rs");
    let hide = source
        .split("fn hide_icons()")
        .nth(1)
        .unwrap()
        .split("fn show_icons")
        .next()
        .unwrap();
    let check = hide.find("divider_is_left(v.ui)").unwrap();
    assert!(check < hide.find("dispatch(Event::Hide)").unwrap());
    // No other path may hide icons without that check.
    assert_eq!(source.matches("dispatch(Event::Hide)").count(), 1);
}

#[test]
fn quitting_keeps_the_saved_item_places() {
    let source = include_str!("../src/macos.rs");
    let quit = source
        .split("fn cleanup(")
        .nth(1)
        .unwrap()
        .split("unsafe fn register_target")
        .next()
        .unwrap();
    assert!(!quit.contains("remove_status_item("));
    assert!(!quit.contains("removeStatusItem:"));
}

#[test]
fn only_the_mover_uses_accessibility_and_it_checks_first() {
    const APIS: [&str; 4] = [
        "AXIsProcessTrusted",
        "AXUIElement",
        "CGEventPost",
        "CGWindowListCreateImage",
    ];
    for source in [
        include_str!("../src/macos.rs"),
        include_str!("../src/apps.rs"),
        include_str!("../src/window.rs"),
        include_str!("../src/arrange.rs"),
        include_str!("../src/darwin.rs"),
        include_str!("../src/stats_items.rs"),
        include_str!("../src/system_panel.rs"),
        include_str!("../src/theme.rs"),
    ] {
        for api in APIS {
            assert!(!source.contains(api), "{api}");
        }
    }
    let mover = include_str!("../src/mover.rs");
    assert!(!mover.contains("CGWindowListCreateImage"));
    for entry in ["pub fn scan(", "pub fn drag("] {
        let body = mover.split(entry).nth(1).unwrap();
        let check = body.find("if !is_allowed()").unwrap();
        assert!(check < body.find("items_of").unwrap());
    }
}
