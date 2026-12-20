use crate::catalog::{Catalog, History, ResultRow};
use crate::config::{Config, Shortcut};
use crate::hotkey::Registration;
use crate::view::{Panel, Results, View};
use block2::RcBlock;
use objc2::rc::{Retained, Weak};
use objc2::runtime::ProtocolObject;
use objc2::{DefinedClass, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSAlert, NSApplication, NSApplicationActivationOptions, NSControlTextEditingDelegate, NSScreen,
    NSTextFieldDelegate, NSWindowDelegate, NSWorkspace, NSWorkspaceOpenConfiguration,
};
use objc2_foundation::{
    MainThreadMarker, NSError, NSNotification, NSObject, NSObjectProtocol, NSPoint, NSRect, NSSize,
    NSString, NSURL, ns_string,
};
use std::cell::{Cell, RefCell};
use std::path::PathBuf;

struct Model {
    config: Config,
    catalog: Catalog,
    results: Vec<ResultRow>,
    selected: usize,
}

pub struct ControllerIvars {
    model: RefCell<Model>,
    view: View,
    panel: Retained<Panel>,
    home: PathBuf,
    screen: Cell<NSRect>,
    limit: Cell<usize>,
    visible: Cell<bool>,
    reporting_error: Cell<bool>,
    invalid_config: Cell<bool>,
    registration: RefCell<Option<Registration>>,
    failed_shortcut: Cell<Option<Shortcut>>,
}

define_class!(
    // AppKit invokes the window and text-field delegates on the main thread.
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[ivars = ControllerIvars]
    pub struct Controller;

    unsafe impl NSObjectProtocol for Controller {}

    unsafe impl NSWindowDelegate for Controller {
        #[unsafe(method(windowDidResignKey:))]
        fn window_did_resign_key(&self, _notification: &NSNotification) {
            self.hide();
        }
    }

    unsafe impl NSTextFieldDelegate for Controller {}

    unsafe impl NSControlTextEditingDelegate for Controller {
        #[unsafe(method(controlTextDidChange:))]
        fn control_text_did_change(&self, _notification: &NSNotification) {
            if self.ivars().visible.get() {
                self.update_results();
            }
        }
    }

    impl Controller {
        #[unsafe(method(launchRow:))]
        fn launch_row(&self, row: &objc2_app_kit::NSButton) {
            self.launch(row.tag() as usize);
        }
    }
);

impl Controller {
    pub fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let home = PathBuf::from(objc2_foundation::NSHomeDirectory().to_string());
        let panel = Panel::new(mtm);
        let view = View::new(mtm, &panel);
        let config =
            Config::load(&home.join(".config/launcher/config.toml")).unwrap_or_else(|message| {
                eprintln!("{message} Using default settings.");
                Config::default()
            });
        let catalog = Catalog::new(&home, &History::load());
        let ivars = ControllerIvars {
            model: RefCell::new(Model {
                config,
                catalog,
                results: Vec::new(),
                selected: 0,
            }),
            view,
            panel,
            home,
            screen: Cell::new(NSRect::new(NSPoint::ZERO, NSSize::new(640.0, 480.0))),
            limit: Cell::new(0),
            visible: Cell::new(false),
            reporting_error: Cell::new(false),
            invalid_config: Cell::new(false),
            registration: RefCell::new(None),
            failed_shortcut: Cell::new(None),
        };
        let this: Retained<Self> =
            unsafe { msg_send![super(mtm.alloc::<Self>().set_ivars(ivars)), init] };
        let state = this.ivars();
        state.panel.ivars().set(Weak::new(&this)).ok();
        state
            .panel
            .setDelegate(Some(ProtocolObject::from_ref(&*this)));
        unsafe {
            state
                .view
                .input
                .setDelegate(Some(ProtocolObject::from_ref(&*this)))
        };
        this
    }

    pub fn install_startup_shortcut(&self) -> bool {
        let state = self.ivars();
        let desired = state.model.borrow().config.hotkey;
        match Registration::new(desired) {
            Ok(registration) => {
                state.registration.replace(Some(registration));
                true
            }
            Err(message) if desired != Shortcut::default() => {
                state.failed_shortcut.set(Some(desired));
                match Registration::new(Shortcut::default()) {
                    Ok(registration) => {
                        state.registration.replace(Some(registration));
                        self.shortcut_error(&format!(
                            "{message}\n\nLauncher is using Option+Space."
                        ));
                        true
                    }
                    Err(fallback) => {
                        self.shortcut_error(&format!("{message}\n\n{fallback}"));
                        false
                    }
                }
            }
            Err(message) => {
                self.shortcut_error(&message);
                false
            }
        }
    }

    fn reload_config(&self) -> bool {
        let state = self.ivars();
        let config = match Config::load(&state.home.join(".config/launcher/config.toml")) {
            Ok(config) => config,
            Err(message) => {
                if !state.invalid_config.replace(true) {
                    eprintln!("{message} Keeping the last working settings.");
                }
                return true;
            }
        };
        state.invalid_config.set(false);
        let desired = config.hotkey;
        state.model.borrow_mut().config = config;
        if state
            .registration
            .borrow()
            .as_ref()
            .is_some_and(|registration| registration.shortcut == desired)
        {
            state.failed_shortcut.set(None);
            return true;
        }
        match Registration::new(desired) {
            Ok(registration) => {
                state.registration.replace(Some(registration));
                state.failed_shortcut.set(None);
            }
            Err(message) => {
                if state.failed_shortcut.replace(Some(desired)) != Some(desired) {
                    let current = state
                        .registration
                        .borrow()
                        .as_ref()
                        .map(|value| value.shortcut.label());
                    let detail = current.map_or(message.clone(), |label| {
                        format!("{message}\n\nLauncher is still using {label}.")
                    });
                    self.shortcut_error(&detail);
                    return false;
                }
            }
        }
        true
    }

    fn shortcut_error(&self, message: &str) {
        self.ivars().reporting_error.set(true);
        alert(self.mtm(), "Launcher shortcut unavailable", message);
        self.ivars().reporting_error.set(false);
    }

    pub fn handle_shortcut(&self, id: u32) {
        let state = self.ivars();
        if state.reporting_error.get()
            || state
                .registration
                .borrow()
                .as_ref()
                .is_none_or(|key| key.id() != id)
        {
            return;
        }
        if state.visible.get() {
            self.hide();
        } else {
            self.show();
        }
    }

    fn show(&self) {
        let state = self.ivars();
        let mtm = self.mtm();
        if !self.reload_config() {
            return;
        }
        let screen = NSScreen::mainScreen(mtm).or_else(|| NSScreen::screens(mtm).firstObject());
        if let Some(screen) = screen {
            state.screen.set(screen.visibleFrame());
        }

        let history = History::load();
        {
            let mut model = state.model.borrow_mut();
            model.catalog.refresh(&state.home, &history);
            model.catalog.update_usage(&history);
            state
                .view
                .apply_config(&state.panel, &model.config, state.screen.get());
        }
        state.view.input.setStringValue(ns_string!(""));
        self.update_results();

        state.visible.set(true);
        state.panel.makeKeyAndOrderFront(None);
        state.panel.makeFirstResponder(Some(&state.view.input));
        state.view.configure_editor();
    }

    pub fn hide(&self) {
        let state = self.ivars();
        if state.visible.replace(false) {
            state.panel.orderOut(None);
        }
    }

    fn update_results(&self) {
        let state = self.ivars();
        let query = state.view.input.stringValue().to_string();
        {
            let mut model = state.model.borrow_mut();
            model.results = model.catalog.search(&query);
            model.selected = 0;
        }
        self.render(&query);
    }

    pub fn move_selection(&self, delta: isize) {
        let state = self.ivars();
        let count = state.limit.get();
        if count == 0 {
            return;
        }
        {
            let mut model = state.model.borrow_mut();
            model.selected = (model.selected as isize + delta).rem_euclid(count as isize) as usize;
        }
        self.render(&state.view.input.stringValue().to_string());
    }

    fn render(&self, query: &str) {
        let state = self.ivars();
        let mut model = state.model.borrow_mut();
        let Model {
            config,
            catalog,
            results,
            selected,
        } = &mut *model;
        let data = Results {
            catalog,
            rows: results,
            selected: *selected,
            query,
            max_rows: config.max_results,
        };
        let count = state
            .view
            .render(&state.panel, data, state.screen.get(), self);
        state.limit.set(count);
    }

    pub fn launch_selected(&self) {
        let selected = self.ivars().model.borrow().selected;
        self.launch(selected);
    }

    fn launch(&self, index: usize) {
        let state = self.ivars();
        if !state.visible.get() || index >= state.limit.get() {
            return;
        }
        let (workspace, key, name, path) = {
            let model = state.model.borrow();
            let app = model.catalog.app(model.results[index].app);
            (
                model.catalog.workspace(),
                app.key.clone(),
                app.name.text.clone(),
                app.path.clone(),
            )
        };
        self.hide();
        let url = NSURL::fileURLWithPath_isDirectory(&NSString::from_str(&path), true);
        let config = NSWorkspaceOpenConfiguration::new();
        config.setActivates(true);
        config.setCreatesNewApplicationInstance(false);
        let completion = RcBlock::new(
            move |running: *mut objc2_app_kit::NSRunningApplication, error: *mut NSError| {
                if !running.is_null() {
                    History::record(&key);
                } else {
                    // AppKit owns the NSError for the duration of this callback.
                    let detail = unsafe { error.as_ref() }
                        .map(|error| error.localizedDescription().to_string())
                        .unwrap_or_else(|| "macOS did not open the app.".to_owned());
                    let message = format!("Could not open {name}\n{detail}");
                    dispatch2::DispatchQueue::main().exec_async(move || {
                        if let Some(mtm) = MainThreadMarker::new() {
                            alert(mtm, "Launcher could not open the app", &message);
                        }
                    });
                }
            },
        );
        workspace.openApplicationAtURL_configuration_completionHandler(
            &url,
            &config,
            Some(&completion),
        );
    }
}

pub fn alert(mtm: MainThreadMarker, title: &str, detail: &str) {
    let app = NSApplication::sharedApplication(mtm);
    let previous = if app.isActive() {
        None
    } else {
        NSWorkspace::sharedWorkspace().frontmostApplication()
    };
    #[allow(deprecated)] // The alert may need to come forward when Launcher is inactive.
    app.activateIgnoringOtherApps(true);
    let alert = NSAlert::new(mtm);
    alert.setMessageText(&NSString::from_str(title));
    alert.setInformativeText(&NSString::from_str(detail));
    alert.runModal();
    if app.isActive()
        && let Some(previous) = previous
    {
        previous.activateWithOptions(NSApplicationActivationOptions::empty());
    }
}
