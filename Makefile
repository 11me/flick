.PHONY: app check

app:
	cargo build --locked --release
	mkdir -p target/release/Launcher.app/Contents/MacOS
	install -m 755 target/release/launcher target/release/Launcher.app/Contents/MacOS/Launcher
	install -m 644 Info.plist target/release/Launcher.app/Contents/Info.plist
	codesign --force --sign - target/release/Launcher.app

check:
	cargo fmt --check
	cargo test --locked
	cargo clippy --locked --all-targets -- -D warnings
