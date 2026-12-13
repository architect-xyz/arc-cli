//! Exports the target triple, so that `arc update` downloads the build for it,
//! and refuses a recipe that leaves a credential to the shell of the person.

include!("src/harness/clients.rs");

fn main() {
    let target = std::env::var("TARGET").expect("cargo sets TARGET for a build script");
    println!("cargo:rustc-env=INFERENCE_TARGET={target}");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/harness/clients.rs");
    println!("cargo:rerun-if-changed=recipes");
    check_recipes();
}

/// A guide prints the variables of a recipe, and the person runs the tool in
/// their own shell. A credential variable of the client that the recipe does
/// not name keeps the value of that shell, and the client sends it to the
/// exchange.
fn check_recipes() {
    let mut paths: Vec<_> = std::fs::read_dir("recipes")
        .expect("the recipes folder exists")
        .map(|entry| entry.expect("a recipe can be listed").path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "toml"))
        .collect();
    paths.sort();
    let mut failures = vec![];
    for path in paths {
        let text = std::fs::read_to_string(&path).expect("a recipe can be read");
        let recipe: toml::Table = text
            .parse()
            .unwrap_or_else(|e| panic!("{} is not valid TOML: {e}", path.display()));
        let Some(vars) = recipe
            .get("env")
            .and_then(|env| env.get("vars"))
            .and_then(|vars| vars.as_table())
        else {
            continue;
        };
        for client in CLIENTS {
            let Some(base_url) = client
                .base_url
                .iter()
                .find(|name| vars.contains_key(**name))
            else {
                continue;
            };
            for credential in client.credentials {
                if !vars.contains_key(*credential) {
                    failures.push(format!(
                        "{} sets {base_url} and not {credential}: the client would send the \
                         {credential} of the shell to the exchange. Give it a value, or \"\".",
                        path.display()
                    ));
                }
            }
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}
