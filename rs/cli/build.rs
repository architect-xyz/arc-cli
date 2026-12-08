//! Exports the target triple, so that `arc update` downloads the build for it.

fn main() {
    let target = std::env::var("TARGET").expect("cargo sets TARGET for a build script");
    println!("cargo:rustc-env=INFERENCE_TARGET={target}");
}
