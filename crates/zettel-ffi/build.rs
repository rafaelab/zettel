//! Gives the macOS library the install name `@rpath/libzettel.dylib`, so that it can be moved after it is built.

fn main() {
	println!("cargo::rerun-if-changed=build.rs");

	// `cfg(target_os)` would describe the machine that runs this script, not the target.
	if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
		println!("cargo::rustc-cdylib-link-arg=-Wl,-install_name,@rpath/libzettel.dylib");
	}
}
