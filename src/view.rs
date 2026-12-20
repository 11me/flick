use crate::catalog::{Catalog, ResultRow};
use crate::config::{Color, Config, Mode, Theme};
use crate::controller::{Controller, Selection};
use objc2::rc::{Retained, Weak};
use objc2::{AnyThread, DefinedClass, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::*;
use objc2_foundation::{
    MainThreadMarker, NSArray, NSMutableAttributedString, NSMutableDictionary, NSNumber, NSObject,
    NSPoint, NSRange, NSRect, NSSize, NSString, ns_string,
};
use objc2_quartz_core::CATransaction;
use std::cell::{OnceCell, RefCell};

define_class!(
    // The panel only overrides AppKit methods with their native signatures.
    #[unsafe(super(NSPanel, NSWindow, NSResponder, NSObject))]
    #[ivars = OnceCell<Weak<Controller>>]
    pub struct Panel;

    impl Panel {
        #[unsafe(method(canBecomeKeyWindow))]
        fn can_become_key_window(&self) -> bool {
            true
        }

        #[unsafe(method(sendEvent:))]
        fn send_event(&self, event: &NSEvent) {
            let Some(controller) = (event.r#type() == NSEventType::KeyDown)
                .then(|| self.ivars().get().and_then(Weak::load))
                .flatten()
            else {
                unsafe { msg_send![super(self), sendEvent: event] }
                return;
            };
            let action = key_action(event);
            let instant = controller.instant_enabled();
            let editor = if action.is_some() || instant {
                self.firstResponder()
                    .and_then(|responder| responder.downcast::<NSTextView>().ok())
            } else {
                None
            };
            let marked = editor.as_ref().is_some_and(|editor| editor.hasMarkedText());
            if let Some(action) = action && !marked {
                match action {
                    KeyAction::Hide => controller.hide(),
                    KeyAction::Move(delta) => controller.move_selection(delta),
                    KeyAction::Launch => controller.launch_selected(),
                }
                return;
            }

            let query = if instant && !marked {
                editor.as_deref().and_then(|editor| typed_query(event, editor))
            } else {
                None
            };
            // Let the field editor finish the edit and update the results before launching.
            unsafe { msg_send![super(self), sendEvent: event] }
            if let (Some(query), Some(editor)) = (query, editor)
                && self.isKeyWindow()
                && !editor.hasMarkedText()
                && *editor.string() == *query
            {
                controller.launch_instant(&query);
            }
        }
    }
);

fn typed_query(event: &NSEvent, editor: &NSTextView) -> Option<Retained<NSString>> {
    if event
        .modifierFlags()
        .intersects(NSEventModifierFlags::Command | NSEventModifierFlags::Control)
    {
        return None;
    }
    let characters = event.characters()?;
    if characters.length() == 0 || characters.to_string().chars().any(char::is_control) {
        return None;
    }

    // Only accept the exact change produced by inserting the keystroke.
    let text = editor.string();
    let range = editor.selectedRange();
    if range.location.checked_add(range.length)? > text.length() {
        return None;
    }
    let query = text.stringByReplacingCharactersInRange_withString(range, &characters);
    (*query != *text).then_some(query)
}

enum KeyAction {
    Hide,
    Move(isize),
    Launch,
}

fn key_action(event: &NSEvent) -> Option<KeyAction> {
    let flags = event.modifierFlags()
        & (NSEventModifierFlags::Control
            | NSEventModifierFlags::Command
            | NSEventModifierFlags::Shift
            | NSEventModifierFlags::Option);
    if flags == NSEventModifierFlags::Control {
        return match event
            .charactersIgnoringModifiers()?
            .to_string()
            .to_lowercase()
            .as_str()
        {
            "j" => Some(KeyAction::Move(1)),
            "k" => Some(KeyAction::Move(-1)),
            _ => None,
        };
    }
    if !flags.is_empty() {
        return None;
    }
    // The virtual key codes for Esc, arrow keys and both Enter keys are layout-independent.
    match event.keyCode() {
        0x35 => Some(KeyAction::Hide),
        0x7d => Some(KeyAction::Move(1)),
        0x7e => Some(KeyAction::Move(-1)),
        0x24 | 0x4c => Some(KeyAction::Launch),
        _ => None,
    }
}

impl Panel {
    pub fn new(mtm: MainThreadMarker) -> Retained<Self> {
        // A nonactivating panel borrows keyboard focus from the current app until it closes.
        let panel: Retained<Self> = unsafe {
            msg_send![super(mtm.alloc::<Self>().set_ivars(OnceCell::new())),
                initWithContentRect: rect(0.0, 0.0, 640.0, 54.0),
                styleMask: NSWindowStyleMask::NonactivatingPanel,
                backing: NSBackingStoreType::Buffered,
                defer: false
            ]
        };
        unsafe { panel.setReleasedWhenClosed(false) };
        panel.setTitle(ns_string!("Flick"));
        panel.setFloatingPanel(true);
        panel.setBecomesKeyOnlyIfNeeded(false);
        panel.setHidesOnDeactivate(false);
        panel.setLevel(NSStatusWindowLevel);
        panel.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary
                | NSWindowCollectionBehavior::Transient
                | NSWindowCollectionBehavior::IgnoresCycle,
        );
        panel.setAnimationBehavior(NSWindowAnimationBehavior::None);
        panel.setBackgroundColor(Some(&NSColor::clearColor()));
        panel.setOpaque(false);
        panel
    }
}

define_class!(
    #[unsafe(super(NSView, NSResponder, NSObject))]
    struct FlippedView;

    impl FlippedView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }
    }
);

impl FlippedView {
    fn empty(mtm: MainThreadMarker) -> Retained<Self> {
        unsafe { msg_send![super(mtm.alloc::<Self>().set_ivars(())), initWithFrame: NSRect::ZERO] }
    }
}

define_class!(
    #[unsafe(super(NSButton, NSControl, NSView, NSResponder, NSObject))]
    struct RowButton;

    impl RowButton {
        #[unsafe(method_id(hitTest:))]
        fn hit_test(&self, point: NSPoint) -> Option<Retained<NSView>> {
            let hit: Option<Retained<NSView>> = unsafe { msg_send![super(self), hitTest: point] };
            hit.and_then(|_| {
                // Route hits on the decorative icon and label to the button.
                let view: &NSView = self;
                unsafe { Retained::retain(std::ptr::from_ref(view).cast_mut()) }
            })
        }
    }
);

impl RowButton {
    fn with_frame(mtm: MainThreadMarker, frame: NSRect) -> Retained<Self> {
        unsafe { msg_send![super(mtm.alloc::<Self>().set_ivars(())), initWithFrame: frame] }
    }
}

pub struct View {
    pub input: Retained<NSTextField>,
    root: Retained<FlippedView>,
    blur: Retained<NSVisualEffectView>,
    tint: Retained<NSView>,
    glass: Retained<NSImageView>,
    prompt: Retained<NSTextField>,
    count: Retained<NSTextField>,
    line: Retained<NSView>,
    results: Retained<FlippedView>,
    return_symbol: Option<Retained<NSImage>>,
    style: RefCell<Option<Style>>,
}

struct Style {
    macos: bool,
    width: f64,
    header: f64,
    row: f64,
    icon: f64,
    inset: f64,
    row_font: Retained<NSFont>,
    match_font: Retained<NSFont>,
    foreground: Retained<NSColor>,
    dim: Retained<NSColor>,
    selection: Retained<NSColor>,
    selection_text: Retained<NSColor>,
    matched: Retained<NSColor>,
}

pub struct Results<'a> {
    pub catalog: &'a mut Catalog,
    pub rows: &'a [ResultRow],
    pub selection: &'a mut Selection,
    pub query: &'a str,
    pub max_rows: usize,
    pub discovering: bool,
}

impl View {
    pub fn new(mtm: MainThreadMarker, panel: &Panel) -> Self {
        let root = FlippedView::empty(mtm);
        root.setWantsLayer(true);
        let blur = NSVisualEffectView::initWithFrame(mtm.alloc(), NSRect::ZERO);
        blur.setMaterial(NSVisualEffectMaterial::Menu);
        blur.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
        blur.setState(NSVisualEffectState::Active);
        let tint = NSView::new(mtm);
        tint.setWantsLayer(true);

        let glass = image(
            mtm,
            NSImage::imageWithSystemSymbolName_accessibilityDescription(
                ns_string!("magnifyingglass"),
                None,
            )
            .as_deref(),
        );
        let prompt = NSTextField::labelWithString(ns_string!(">"), mtm);
        let input = NSTextField::new(mtm);
        input.setBordered(false);
        input.setBezeled(false);
        input.setDrawsBackground(false);
        input.setEditable(true);
        input.setSelectable(true);
        input.setUsesSingleLineMode(true);
        input.setFocusRingType(NSFocusRingType::None);
        input.setAutomaticTextCompletionEnabled(false);
        input.setAccessibilityLabel(Some(ns_string!("Search apps")));
        let count = NSTextField::labelWithString(ns_string!(""), mtm);
        count.setAlignment(NSTextAlignment::Right);

        let line = NSView::new(mtm);
        line.setWantsLayer(true);
        let results = FlippedView::empty(mtm);
        for child in [
            &*blur as &NSView,
            &tint,
            &glass,
            &prompt,
            &input,
            &count,
            &line,
            &results,
        ] {
            root.addSubview(child);
        }
        panel.setContentView(Some(&root));
        panel.setInitialFirstResponder(Some(&input));

        Self {
            root,
            input,
            blur,
            tint,
            glass,
            prompt,
            count,
            line,
            results,
            return_symbol: NSImage::imageWithSystemSymbolName_accessibilityDescription(
                ns_string!("return"),
                None,
            ),
            style: RefCell::new(None),
        }
    }

    pub fn apply_config(&self, panel: &Panel, config: &Config, screen: NSRect) {
        let mtm = panel.mtm();
        let app = NSApplication::sharedApplication(mtm);
        let (aqua, dark_aqua) = unsafe { (NSAppearanceNameAqua, NSAppearanceNameDarkAqua) };
        let system_dark = app
            .effectiveAppearance()
            .bestMatchFromAppearancesWithNames(&NSArray::from_slice(&[aqua, dark_aqua]))
            .is_some_and(|name| &*name == dark_aqua);
        let dark = match config.mode {
            Mode::Auto => system_dark,
            Mode::Dark => true,
            Mode::Light => false,
        };
        let appearance = if dark { dark_aqua } else { aqua };
        panel.setAppearance(NSAppearance::appearanceNamed(appearance).as_deref());
        let palette = config.palette(system_dark);
        let foreground = color(palette.foreground);
        let dim = color(palette.dim);
        let selection = color(palette.selection);
        let background = color(palette.background);
        let macos = config.theme == Theme::Macos;
        let width = config.width.min((screen.size.width - 32.0).max(220.0));
        let compact = width < 480.0;
        let inset = if macos && !compact { 17.0 } else { 14.0 };
        let input_size = if macos && compact && config.input_size == 22.0 {
            19.0
        } else {
            config.input_size
        };
        let input_font = font(&config.font_family, input_size);
        let row_font = font(&config.font_family, config.font_size);
        let match_font = if config.font_family.eq_ignore_ascii_case("system") {
            NSFont::systemFontOfSize_weight(config.font_size, unsafe { NSFontWeightSemibold })
        } else {
            NSFontManager::sharedFontManager(mtm)
                .convertFont_toHaveTrait(&row_font, NSFontTraitMask::BoldFontMask)
        };
        let input_h = font_height(&input_font);
        let header_min: f64 = if macos {
            if compact { 50.0 } else { 54.0 }
        } else {
            44.0
        };
        let header = header_min.max(input_h + 14.0);
        let icon = if config.show_icons {
            config.icon_size
        } else {
            0.0
        };
        let row = (if macos { 36.0_f64 } else { 34.0_f64 })
            .max(icon + 10.0)
            .max(font_height(&row_font) + 12.0);

        if let Some(layer) = self.root.layer() {
            let radius = if macos && compact && config.corner_radius == 16.0 {
                14.0
            } else {
                config.corner_radius
            };
            layer.setMasksToBounds(true);
            layer.setCornerRadius(radius);
            layer.setBorderWidth(config.border_width);
            layer.setBorderColor(Some(&color(palette.border).CGColor()));
        }
        panel.setHasShadow(config.shadow);
        self.blur.setHidden(!config.blur);
        let tint = if config.blur {
            background.colorWithAlphaComponent(0.76)
        } else {
            background
        };
        fill(&self.tint, &tint);
        fill(&self.line, &color(palette.separator));

        self.glass.setHidden(!macos);
        self.glass.setContentTintColor(Some(&dim));
        let symbol = if compact { 18.0 } else { 20.0 };
        self.glass.setFrame(rect(
            inset,
            ((header - symbol) / 2.0).round(),
            symbol,
            symbol,
        ));
        self.prompt.setHidden(macos);
        self.prompt.setFont(Some(&match_font));
        self.prompt.setTextColor(Some(&selection));
        self.prompt.sizeToFit();
        self.prompt.setFrameOrigin(NSPoint::new(
            inset - 2.0,
            ((header - self.prompt.frame().size.height) / 2.0).round(),
        ));
        self.count.setHidden(macos);
        self.count.setFont(Some(&row_font));
        self.count.setTextColor(Some(&dim));
        let count_w = if macos { 0.0 } else { 76.0 };
        let count_x = width - inset - count_w;
        self.count.setFrame(rect(
            count_x,
            ((header - font_height(&row_font)) / 2.0).round(),
            count_w,
            font_height(&row_font),
        ));

        let input_x = if macos {
            inset + symbol + 8.0
        } else {
            self.prompt.frame().origin.x + self.prompt.frame().size.width + 8.0
        };
        self.input.setFont(Some(&input_font));
        self.input.setTextColor(Some(&foreground));
        self.input.setFrame(rect(
            input_x,
            ((header - input_h) / 2.0).round(),
            count_x - input_x - 4.0,
            input_h,
        ));
        let placeholder = if macos {
            ns_string!("Search apps")
        } else {
            ns_string!("app name")
        };
        self.input
            .setPlaceholderAttributedString(Some(&styled(placeholder, &input_font, &dim)));
        self.line
            .setFrame(rect(0.0, header, width, if macos { 0.5 } else { 1.0 }));

        self.style.replace(Some(Style {
            macos,
            width,
            header,
            row,
            icon,
            inset,
            row_font,
            match_font,
            foreground,
            dim,
            selection,
            selection_text: color(palette.selection_text),
            matched: color(palette.matched),
        }));
    }

    pub fn configure_editor(&self) {
        let Some(editor) = self
            .input
            .currentEditor()
            .and_then(|editor| editor.downcast::<NSTextView>().ok())
        else {
            return;
        };
        if let Some(style) = &*self.style.borrow() {
            editor.setInsertionPointColor(Some(&style.selection));
        }
        editor.setContinuousSpellCheckingEnabled(false);
        editor.setAutomaticSpellingCorrectionEnabled(false);
        editor.setAutomaticQuoteSubstitutionEnabled(false);
        editor.setAutomaticDashSubstitutionEnabled(false);
        editor.setAutomaticTextCompletionEnabled(false);
    }

    pub fn render(
        &self,
        panel: &Panel,
        data: Results<'_>,
        screen: NSRect,
        controller: &Controller,
    ) {
        let style = self.style.borrow();
        let Some(style) = style.as_ref() else {
            return;
        };
        let mtm = panel.mtm();
        let top_margin = (screen.size.height * 0.21).round();
        let room = screen.size.height - top_margin - style.header - 24.0;
        let visible = data
            .rows
            .len()
            .min(data.max_rows)
            .min((room / style.row).floor().max(1.0) as usize);
        let list_h = visible.max(1) as f64 * style.row + 12.0;
        let height = style.header + list_h;
        let local_frame = rect(0.0, 0.0, style.width, height);
        let window_frame = rect(
            screen.origin.x + ((screen.size.width - style.width) / 2.0).round(),
            screen.origin.y + screen.size.height - top_margin - height,
            style.width,
            height,
        );

        CATransaction::begin();
        CATransaction::setDisableActions(true);
        if panel.frame() != window_frame {
            panel.setFrame_display(window_frame, true);
            self.blur.setFrame(local_frame);
            self.tint.setFrame(local_frame);
            panel.invalidateShadow();
        }
        self.results
            .setFrame(rect(0.0, style.header, style.width, list_h));
        if !style.macos {
            self.count.setStringValue(&NSString::from_str(&format!(
                "{}/{}",
                data.rows.len(),
                data.catalog.count()
            )));
        }

        let rows = data.selection.visible_range(data.rows.len(), visible);
        let mut subviews: Vec<Retained<NSView>> = Vec::with_capacity(visible.max(1));
        for (slot, index) in rows.enumerate() {
            let result = &data.rows[index];
            let app_icon = (style.icon > 0.0).then(|| data.catalog.icon(result.app));
            let name = &data.catalog.app(result.app).name.text;
            let frame = rect(
                6.0,
                6.0 + slot as f64 * style.row,
                style.width - 12.0,
                style.row,
            );
            let row = RowButton::with_frame(mtm, frame);
            row.setTransparent(true);
            row.setBordered(false);
            row.setRefusesFirstResponder(true);
            row.setTag(index as isize);
            row.setAccessibilityLabel(Some(&NSString::from_str(name)));
            let selected = index == data.selection.index();
            row.setAccessibilitySelected(selected);
            unsafe {
                row.setTarget(Some(controller));
                row.setAction(Some(sel!(launchRow:)));
            }
            if selected {
                row.setWantsLayer(true);
                if let Some(layer) = row.layer() {
                    layer.setCornerRadius(if style.macos { 8.0 } else { 0.0 });
                    layer.setBackgroundColor(Some(&style.selection.CGColor()));
                }
            }

            let icon_x = 9.0;
            if let Some(app_icon) = app_icon {
                let icon = image(mtm, Some(&app_icon));
                icon.setFrame(rect(
                    icon_x,
                    ((style.row - style.icon) / 2.0).round(),
                    style.icon,
                    style.icon,
                ));
                row.addSubview(&icon);
            }
            let label_x = if style.icon > 0.0 {
                icon_x + style.icon + 10.0
            } else {
                icon_x
            };
            let label = NSTextField::labelWithString(ns_string!(""), mtm);
            let name = NSString::from_str(name);
            let base = if selected {
                &style.selection_text
            } else {
                &style.foreground
            };
            let marked = styled(&name, &style.row_font, base);
            for range in &result.matched.ranges {
                let range = NSRange::new(range.start, range.len());
                unsafe {
                    marked.addAttribute_value_range(NSFontAttributeName, &style.match_font, range);
                    if !selected {
                        marked.addAttribute_value_range(
                            NSForegroundColorAttributeName,
                            &style.matched,
                            range,
                        );
                    } else if !style.macos {
                        marked.addAttribute_value_range(
                            NSUnderlineStyleAttributeName,
                            &NSNumber::new_i32(1),
                            range,
                        );
                    }
                }
            }
            label.setAttributedStringValue(&marked);
            label.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
            label.setAccessibilityElement(false);
            let label_h = font_height(&style.row_font);
            let end_pad = if style.macos { 32.0 } else { 10.0 };
            label.setFrame(rect(
                label_x,
                ((style.row - label_h) / 2.0).round(),
                frame.size.width - label_x - end_pad,
                label_h,
            ));
            row.addSubview(&label);
            if selected && style.macos {
                let glyph = image(mtm, self.return_symbol.as_deref());
                glyph
                    .setContentTintColor(Some(&style.selection_text.colorWithAlphaComponent(0.85)));
                glyph.setFrame(rect(
                    frame.size.width - 24.0,
                    ((style.row - 14.0) / 2.0).round(),
                    14.0,
                    14.0,
                ));
                row.addSubview(&glyph);
            }
            subviews.push(row.into_super().into_super().into_super());
        }

        if visible == 0 {
            let text = if data.discovering && data.catalog.count() == 0 {
                "Finding apps…".to_owned()
            } else if data.catalog.count() == 0 {
                "No apps found".to_owned()
            } else if style.macos {
                format!("No apps match “{}”", data.query.trim())
            } else {
                "no match".to_owned()
            };
            let label = NSTextField::labelWithString(&NSString::from_str(&text), mtm);
            label.setFont(Some(&style.row_font));
            label.setTextColor(Some(&style.dim));
            label.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
            let label_h = font_height(&style.row_font);
            label.setFrame(rect(
                style.inset,
                6.0 + ((style.row - label_h) / 2.0).round(),
                style.width - style.inset * 2.0,
                label_h,
            ));
            subviews.push(Retained::into_super(label).into_super());
        }

        self.results
            .setSubviews(&NSArray::from_retained_slice(&subviews));
        CATransaction::commit();
    }
}

fn rect(x: f64, y: f64, width: f64, height: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(width, height))
}

fn color(value: Color) -> Retained<NSColor> {
    let [r, g, b] = value.rgb();
    NSColor::colorWithSRGBRed_green_blue_alpha(r, g, b, 1.0)
}

fn font(family: &str, size: f64) -> Retained<NSFont> {
    if !family.eq_ignore_ascii_case("system")
        && let Some(font) = NSFont::fontWithName_size(&NSString::from_str(family), size)
    {
        return font;
    }
    NSFont::systemFontOfSize(size)
}

fn font_height(font: &NSFont) -> f64 {
    (font.ascender() - font.descender() + font.leading()).ceil() + 4.0
}

fn fill(view: &NSView, color: &NSColor) {
    if let Some(layer) = view.layer() {
        layer.setBackgroundColor(Some(&color.CGColor()));
    }
}

fn image(mtm: MainThreadMarker, image: Option<&NSImage>) -> Retained<NSImageView> {
    let view = NSImageView::new(mtm);
    view.setImage(image);
    view.setImageScaling(NSImageScaling::ScaleProportionallyUpOrDown);
    view.setAccessibilityElement(false);
    view
}

fn styled(text: &NSString, font: &NSFont, color: &NSColor) -> Retained<NSMutableAttributedString> {
    let attributes = NSMutableDictionary::new();
    unsafe {
        attributes.insert(NSFontAttributeName, font as &objc2::runtime::AnyObject);
        attributes.insert(
            NSForegroundColorAttributeName,
            color as &objc2::runtime::AnyObject,
        );
        NSMutableAttributedString::initWithString_attributes(
            NSMutableAttributedString::alloc(),
            text,
            Some(&attributes),
        )
    }
}
