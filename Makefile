.PHONY: app check

app:
	cargo build --locked --release
	mkdir -p target/release/Flick.app/Contents/MacOS
	install -m 755 target/release/flick target/release/Flick.app/Contents/MacOS/Flick
	install -m 644 Info.plist target/release/Flick.app/Contents/Info.plist
	codesign --force --sign - target/release/Flick.app

check:
	cargo fmt --check
	cargo test --locked
	cargo clippy --locked --all-targets -- -D warnings
