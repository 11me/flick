use crate::search::{Match, Name, Usage, fuzzy, query_letters};
use objc2::rc::Retained;
use objc2_app_kit::{NSImage, NSWorkspace};
use objc2_foundation::{
    NSArray, NSBundle, NSDictionary, NSFileManager, NSMutableDictionary, NSNumber, NSString,
    NSUserDefaults, ns_string,
};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

// Keep the original bundle identifier in Info.plist to preserve saved launch history.
const SELF_BUNDLE_ID: &str = "local.launcher";

pub struct App {
    pub key: String,
    pub name: Name,
    pub path: String,
    usage: Usage,
}

pub struct ResultRow {
    pub app: usize,
    pub matched: Match,
}

pub struct Catalog {
    apps: Vec<App>,
    icons: HashMap<String, Retained<NSImage>>,
    workspace: Retained<NSWorkspace>,
}

impl Catalog {
    pub fn new() -> Self {
        Self {
            apps: Vec::new(),
            icons: HashMap::new(),
            workspace: NSWorkspace::sharedWorkspace(),
        }
    }

    pub fn replace_apps(&mut self, apps: Vec<App>, history: &History) {
        let paths: HashSet<_> = apps.iter().map(|app| &app.path).collect();
        self.icons.retain(|path, _| paths.contains(path));
        self.apps = apps;
        self.update_usage(history);
    }

    pub fn count(&self) -> usize {
        self.apps.len()
    }

    pub fn search(&self, query: &str) -> Vec<ResultRow> {
        let now = timestamp();
        let query = query_letters(query);
        let mut matches = self
            .apps
            .iter()
            .enumerate()
            .filter_map(|(app, entry)| {
                Some(ResultRow {
                    app,
                    matched: fuzzy(&entry.name, &query)?,
                })
            })
            .collect::<Vec<_>>();
        matches.sort_unstable_by(|left, right| {
            let a = self.app(left.app);
            let b = self.app(right.app);
            right
                .matched
                .score
                .cmp(&left.matched.score)
                .then_with(|| b.usage.weight(now).cmp(&a.usage.weight(now)))
                .then_with(|| a.name.order().cmp(b.name.order()))
                .then_with(|| a.path.cmp(&b.path))
        });
        matches
    }

    pub fn app(&self, index: usize) -> &App {
        &self.apps[index]
    }

    pub fn icon(&mut self, index: usize) -> Retained<NSImage> {
        let path = &self.apps[index].path;
        if let Some(icon) = self.icons.get(path) {
            return icon.clone();
        }
        let icon = self.workspace.iconForFile(&NSString::from_str(path));
        self.icons.insert(path.clone(), icon.clone());
        icon
    }

    pub fn workspace(&self) -> Retained<NSWorkspace> {
        self.workspace.clone()
    }
}

pub fn discover(home: &Path) -> Vec<App> {
    let mut paths = Vec::new();
    for root in [
        home.join("Applications"),
        PathBuf::from("/Applications"),
        PathBuf::from("/System/Applications"),
        PathBuf::from("/System/Library/CoreServices/Applications"),
    ] {
        let start = paths.len();
        app_paths(&root, &mut paths);
        paths[start..].sort_unstable();
    }
    // Finder is the user-facing application in CoreServices itself.
    paths.push(PathBuf::from("/System/Library/CoreServices/Finder.app"));

    let manager = NSFileManager::new();
    let mut seen = HashSet::new();
    paths
        .into_iter()
        .filter_map(|path| {
            let path = path.to_str()?;
            let native_path = NSString::from_str(path);
            let bundle = NSBundle::bundleWithPath(&native_path)?;
            let info = bundle.infoDictionary()?;
            let agent = |key| {
                info.objectForKey(key)
                    .and_then(|value| {
                        value
                            .downcast::<NSNumber>()
                            .ok()
                            .map(|value| value.boolValue())
                    })
                    .unwrap_or(false)
            };
            if agent(ns_string!("LSBackgroundOnly")) || bundle.executableURL().is_none() {
                return None;
            }
            let key = bundle
                .bundleIdentifier()
                .map(|id| id.to_string())
                .unwrap_or_else(|| path.to_owned());
            if key == SELF_BUNDLE_ID || !seen.insert(key.clone()) {
                return None;
            }
            let name = bundle
                .localizedInfoDictionary()
                .and_then(|info| {
                    info.objectForKey(ns_string!("CFBundleDisplayName"))
                        .and_then(|value| value.downcast::<NSString>().ok())
                })
                .map(|name| name.to_string())
                .filter(|name| !name.trim().is_empty())
                .unwrap_or_else(|| manager.displayNameAtPath(&native_path).to_string());
            let name = name.strip_suffix(".app").unwrap_or(&name);
            Some(App {
                key,
                name: Name::new(name.to_owned()),
                path: path.to_owned(),
                usage: Usage::default(),
            })
        })
        .collect()
}

fn app_paths(dir: &Path, apps: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        if name.as_encoded_bytes().starts_with(b".") {
            continue;
        }
        let path = entry.path();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        match path.extension().and_then(|extension| extension.to_str()) {
            Some(extension) if extension.eq_ignore_ascii_case("app") => {
                if kind.is_dir() || (kind.is_symlink() && path.is_dir()) {
                    apps.push(path);
                }
            }
            Some("bundle" | "framework" | "plugin" | "appex" | "xpc" | "kext" | "pkg") => {}
            _ if kind.is_dir() => app_paths(&path, apps),
            _ => {}
        }
    }
}

#[derive(Default)]
pub struct History {
    entries: HashMap<String, Usage>,
}

impl History {
    pub fn load() -> Self {
        let mut history = Self::default();
        let Some(entries) =
            NSUserDefaults::standardUserDefaults().dictionaryForKey(ns_string!("LaunchHistory"))
        else {
            return history;
        };
        for key in entries.keys() {
            let Some(pair) = entries
                .objectForKey(&key)
                .and_then(|value| value.downcast::<NSArray>().ok())
            else {
                continue;
            };
            if pair.count() != 2 {
                continue;
            }
            let Ok(launches) = pair.objectAtIndex(0).downcast::<NSNumber>() else {
                continue;
            };
            let Ok(last) = pair.objectAtIndex(1).downcast::<NSNumber>() else {
                continue;
            };
            history.entries.insert(
                key.to_string(),
                Usage {
                    launches: launches.unsignedIntValue(),
                    last_launch: last.unsignedLongLongValue(),
                },
            );
        }
        history
    }

    pub fn record(key: &str) {
        static WRITE_LOCK: Mutex<()> = Mutex::new(());
        let Ok(_guard) = WRITE_LOCK.lock() else {
            return;
        };
        let mut history = Self::load();
        let usage = history.entries.entry(key.to_owned()).or_default();
        usage.launches = usage.launches.saturating_add(1);
        usage.last_launch = timestamp();
        let values = NSMutableDictionary::<NSString, NSArray<NSNumber>>::new();
        for (key, usage) in history.entries {
            let count = NSNumber::new_u32(usage.launches);
            let last = NSNumber::new_u64(usage.last_launch);
            let pair = NSArray::from_retained_slice(&[count, last]);
            values.insert(&*NSString::from_str(&key), &pair);
        }
        let dict: &NSDictionary<NSString, NSArray<NSNumber>> = &values;
        // The dictionary contains only property-list types.
        unsafe {
            NSUserDefaults::standardUserDefaults()
                .setObject_forKey(Some(dict), ns_string!("LaunchHistory"))
        };
    }

    fn get(&self, key: &str) -> Usage {
        self.entries.get(key).copied().unwrap_or_default()
    }
}

impl Catalog {
    pub fn update_usage(&mut self, usage: &History) {
        for app in &mut self.apps {
            app.usage = usage.get(&app.key);
        }
    }
}

fn timestamp() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
