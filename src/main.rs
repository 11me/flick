mod catalog;
mod config;
mod controller;
mod hotkey;
mod launch_env;
mod search;
mod view;

use objc2::rc::autoreleasepool;
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy, NSMenu, NSMenuItem};
use objc2_foundation::{MainThreadMarker, ns_string};
use std::process::ExitCode;

fn main() -> ExitCode {
    if let Err(error) = launch_env::sanitize() {
        eprintln!("Flick could not prepare its launch environment: {error}");
        return ExitCode::FAILURE;
    }

    autoreleasepool(|_| {
        let mtm = MainThreadMarker::new().unwrap();
        let app = NSApplication::sharedApplication(mtm);
        app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
        install_menu(&app, mtm);

        let controller = controller::Controller::new(mtm);
        let _handler = match hotkey::Handler::install(&controller) {
            Ok(handler) => handler,
            Err(status) => {
                controller::alert(
                    mtm,
                    "Flick could not start",
                    &format!("Could not install the shortcut handler (macOS error {status})."),
                );
                return ExitCode::FAILURE;
            }
        };
        if !controller.install_startup_shortcut() {
            return ExitCode::FAILURE;
        }
        controller.refresh_catalog();
        app.run();
        ExitCode::SUCCESS
    })
}

fn install_menu(app: &NSApplication, mtm: MainThreadMarker) {
    let menu = NSMenu::new(mtm);
    let app_item = NSMenuItem::new(mtm);
    let app_menu = NSMenu::new(mtm);
    // These actions use AppKit's responder chain.
    unsafe {
        app_menu.addItemWithTitle_action_keyEquivalent(
            ns_string!("Quit Flick"),
            Some(objc2::sel!(terminate:)),
            ns_string!("q"),
        )
    };
    app_item.setSubmenu(Some(&app_menu));
    menu.addItem(&app_item);

    let edit_item = NSMenuItem::new(mtm);
    let edit = NSMenu::initWithTitle(mtm.alloc(), ns_string!("Edit"));
    for (title, action, key) in [
        (ns_string!("Undo"), objc2::sel!(undo:), ns_string!("z")),
        (ns_string!("Cut"), objc2::sel!(cut:), ns_string!("x")),
        (ns_string!("Copy"), objc2::sel!(copy:), ns_string!("c")),
        (ns_string!("Paste"), objc2::sel!(paste:), ns_string!("v")),
        (
            ns_string!("Select All"),
            objc2::sel!(selectAll:),
            ns_string!("a"),
        ),
    ] {
        unsafe { edit.addItemWithTitle_action_keyEquivalent(title, Some(action), key) };
    }
    edit_item.setSubmenu(Some(&edit));
    menu.addItem(&edit_item);
    app.setMainMenu(Some(&menu));
}
