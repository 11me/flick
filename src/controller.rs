use crate::catalog::{App, Catalog, History, ResultRow, discover};
use crate::config::{Config, ConfigError, Shortcut};
use crate::hotkey::Registration;
use crate::search::is_unique_prefix;
use crate::view::{Panel, Results, View};
use block2::RcBlock;
use dispatch2::{DispatchQoS, DispatchQueue, GlobalQueueIdentifier, MainThreadBound};
use objc2::rc::{Retained, Weak, autoreleasepool};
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
use std::ops::Range;
use std::path::PathBuf;
use std::time::{Duration, Instant};

const REFRESH_INTERVAL: Duration = Duration::from_secs(15);

#[derive(Clone, Copy)]
enum Discovery {
    NotStarted,
    Running,
    Finished(Instant),
}

#[derive(Default)]
pub struct Selection {
    index: usize,
    first_visible: usize,
}

impl Selection {
    pub fn index(&self) -> usize {
        self.index
    }

    fn move_by(&mut self, delta: isize, count: usize) {
        self.index = (self.index as isize + delta).rem_euclid(count as isize) as usize;
    }

    pub fn visible_range(&mut self, count: usize, visible: usize) -> Range<usize> {
        if visible == 0 {
            self.first_visible = 0;
            return 0..0;
        }
        self.first_visible = self
            .first_visible
            .clamp((self.index + 1).saturating_sub(visible), self.index)
            .min(count - visible);
        self.first_visible..self.first_visible + visible
    }
}

struct Model {
    config: Config,
    catalog: Catalog,
    results: Vec<ResultRow>,
    selection: Selection,
}

pub struct ControllerIvars {
    model: RefCell<Model>,
    view: View,
    panel: Retained<Panel>,
    home: PathBuf,
    screen: Cell<NSRect>,
    discovery: Cell<Discovery>,
    visible: Cell<bool>,
    reporting_error: Cell<bool>,
    invalid_config: Cell<Option<ConfigError>>,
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
            // Discovery can replace rows while AppKit is tracking a click.
            if row.window().is_some() {
                self.launch(row.tag() as usize);
            }
        }
    }
);

impl Controller {
    pub fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let home = PathBuf::from(objc2_foundation::NSHomeDirectory().to_string());
        let panel = Panel::new(mtm);
        let view = View::new(mtm, &panel);
        let ivars = ControllerIvars {
            model: RefCell::new(Model {
                config: Config::default(),
                catalog: Catalog::new(),
                results: Vec::new(),
                selection: Selection::default(),
            }),
            view,
            panel,
            home,
            screen: Cell::new(NSRect::new(NSPoint::ZERO, NSSize::new(640.0, 480.0))),
            discovery: Cell::new(Discovery::NotStarted),
            visible: Cell::new(false),
            reporting_error: Cell::new(false),
            invalid_config: Cell::new(None),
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
        let mut invalid_hotkey = None;
        match Config::load(&state.home.join(".config/flick/config.toml")) {
            Ok(config) => state.model.borrow_mut().config = config,
            Err(ConfigError::Hotkey) => {
                state.invalid_config.set(Some(ConfigError::Hotkey));
                invalid_hotkey = Some(ConfigError::Hotkey.message());
            }
            Err(error) => eprintln!("{} Using default settings.", error.message()),
        }
        let desired = state.model.borrow().config.hotkey;
        let registration = Registration::new(desired).map_err(|message| match invalid_hotkey {
            Some(error) => format!("{error}\n\n{message}"),
            None => message,
        });
        match registration {
            Ok(registration) => {
                state.registration.replace(Some(registration));
                if let Some(message) = invalid_hotkey {
                    self.shortcut_error(message);
                }
                true
            }
            Err(message) if desired != Shortcut::OptionSpace => {
                state.failed_shortcut.set(Some(desired));
                match Registration::new(Shortcut::OptionSpace) {
                    Ok(registration) => {
                        state.registration.replace(Some(registration));
                        self.shortcut_error(&message);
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
        let config = match Config::load(&state.home.join(".config/flick/config.toml")) {
            Ok(config) => config,
            Err(error) => {
                if state.invalid_config.replace(Some(error)) != Some(error) {
                    let message = error.message();
                    if error == ConfigError::Hotkey {
                        self.shortcut_error(message);
                        return false;
                    }
                    eprintln!("{message} Keeping the last working settings.");
                }
                return true;
            }
        };
        state.invalid_config.set(None);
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
                    self.shortcut_error(&message);
                    return false;
                }
            }
        }
        true
    }

    fn shortcut_error(&self, message: &str) {
        let state = self.ivars();
        let current = state
            .registration
            .borrow()
            .as_ref()
            .map(|registration| registration.shortcut.label());
        let detail = current.map(|label| format!("{message}\n\nFlick is using {label}."));
        state.reporting_error.set(true);
        alert(
            self.mtm(),
            "Flick shortcut unavailable",
            detail.as_deref().unwrap_or(message),
        );
        state.reporting_error.set(false);
    }

    pub fn handle_shortcut(&self, id: u32, pressed: bool) {
        let state = self.ivars();
        let starts_press = state
            .registration
            .borrow()
            .as_ref()
            .is_some_and(|key| key.starts_press(id, pressed));
        if !starts_press || state.reporting_error.get() {
            return;
        }
        if state.visible.get() {
            self.hide();
        } else {
            self.show();
        }
    }

    pub fn refresh_catalog(&self) {
        let state = self.ivars();
        match state.discovery.get() {
            Discovery::Running => return,
            Discovery::Finished(at) if at.elapsed() < REFRESH_INTERVAL => return,
            Discovery::NotStarted | Discovery::Finished(_) => {}
        }
        state.discovery.set(Discovery::Running);

        let home = state.home.clone();
        let controller =
            MainThreadBound::new(state.panel.ivars().get().unwrap().clone(), self.mtm());
        DispatchQueue::global_queue(GlobalQueueIdentifier::QualityOfService(
            DispatchQoS::Default,
        ))
        .exec_async(move || {
            let apps = autoreleasepool(|_| discover(&home));
            DispatchQueue::main().exec_async(move || {
                let mtm = MainThreadMarker::new().unwrap();
                if let Some(controller) = controller.get(mtm).load() {
                    controller.finish_discovery(apps);
                }
            });
        });
    }

    fn finish_discovery(&self, apps: Vec<App>) {
        let state = self.ivars();
        state.discovery.set(Discovery::Finished(Instant::now()));
        let mut model = state.model.borrow_mut();
        let selected_key = model
            .results
            .get(model.selection.index())
            .map(|row| model.catalog.app(row.app).key().to_owned());
        let Model {
            config, catalog, ..
        } = &mut *model;
        catalog.replace_apps(apps, config, &History::load());
        model.results.clear();

        if state.visible.get() {
            let query = state.view.input.stringValue().to_string();
            model.results = model.catalog.search(&query);
            let selected = selected_key.and_then(|key| {
                model
                    .results
                    .iter()
                    .position(|row| model.catalog.app(row.app).key() == key)
            });
            if let Some(index) = selected {
                model.selection.index = index;
            } else {
                model.selection = Selection::default();
            }
            drop(model);
            self.render(&query);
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

        self.refresh_catalog();
        {
            let mut model = state.model.borrow_mut();
            let Model {
                config, catalog, ..
            } = &mut *model;
            catalog.prepare(config, &History::load());
            state
                .view
                .apply_config(&state.panel, config, state.screen.get());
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
            model.selection = Selection::default();
        }
        self.render(&query);
    }

    pub fn move_selection(&self, delta: isize) {
        let state = self.ivars();
        {
            let mut model = state.model.borrow_mut();
            let count = model.results.len();
            if count == 0 {
                return;
            }
            model.selection.move_by(delta, count);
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
            selection,
        } = &mut *model;
        let data = Results {
            catalog,
            rows: results,
            selection,
            query,
            max_rows: config.max_results,
            discovering: matches!(state.discovery.get(), Discovery::Running),
        };
        state
            .view
            .render(&state.panel, data, state.screen.get(), self);
    }

    pub fn launch_selected(&self) {
        let selected = self.ivars().model.borrow().selection.index();
        self.launch(selected);
    }

    pub fn instant_enabled(&self) -> bool {
        let state = self.ivars();
        state.visible.get() && state.model.borrow().config.instant
    }

    pub fn launch_instant(&self, query: &NSString) {
        let state = self.ivars();
        if !state.visible.get() || &*state.view.input.stringValue() != query {
            return;
        }
        let unique_prefix = {
            let model = state.model.borrow();
            is_unique_prefix(
                &query.to_string(),
                model
                    .results
                    .iter()
                    .map(|row| &model.catalog.app(row.app).name),
            )
        };
        if unique_prefix {
            self.launch(0);
        }
    }

    fn launch(&self, index: usize) {
        let state = self.ivars();
        if !state.visible.get() {
            return;
        }
        let (workspace, key, name, path) = {
            let model = state.model.borrow();
            let Some(result) = model.results.get(index) else {
                return;
            };
            let app = model.catalog.app(result.app);
            (
                model.catalog.workspace(),
                app.key().to_owned(),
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
                            alert(mtm, "Flick could not open the app", &message);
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
    #[allow(deprecated)] // The alert may need to come forward when Flick is inactive.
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

#[cfg(test)]
mod tests {
    use super::Selection;

    #[test]
    fn walks_past_visible_rows_and_wraps_at_all_matches() {
        let mut selection = Selection::default();
        assert_eq!(selection.visible_range(6, 3), 0..3);

        for index in 1..6 {
            selection.move_by(1, 6);
            assert_eq!(selection.index(), index);
            assert!(selection.visible_range(6, 3).contains(&index));
        }
        assert_eq!(selection.visible_range(6, 3), 3..6);

        selection.move_by(1, 6);
        assert_eq!(selection.index(), 0);
        assert_eq!(selection.visible_range(6, 3), 0..3);

        selection.move_by(-1, 6);
        assert_eq!(selection.index(), 5);
        assert_eq!(selection.visible_range(6, 3), 3..6);
        selection.move_by(-1, 6);
        assert_eq!(selection.visible_range(6, 3), 3..6);
        selection.move_by(-2, 6);
        assert_eq!(selection.visible_range(6, 3), 2..5);
    }
}
