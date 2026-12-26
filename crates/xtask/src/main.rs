use anyhow::{Result, ensure};
use std::{fs, path::Path, process::Command};

fn run(program: &str, args: &[&str]) -> Result<()> {
    ensure!(
        Command::new(program).args(args).status()?.success(),
        "{program} failed"
    );
    Ok(())
}

fn main() -> Result<()> {
    let site = Path::new("target/release/site");
    run(
        "cargo",
        &[
            "build",
            "--locked",
            "--release",
            "--target-dir",
            "target",
            "-p",
            "server",
            "-p",
            "bridge",
        ],
    )?;
    run(
        "cargo",
        &[
            "build",
            "--locked",
            "--release",
            "--target-dir",
            "target",
            "--target",
            "wasm32-unknown-unknown",
            "-p",
            "web",
        ],
    )?;
    fs::create_dir_all(site)?;
    wasm_bindgen_cli_support::Bindgen::new()
        .input_path("target/wasm32-unknown-unknown/release/web.wasm")
        .web(true)?
        .typescript(false)
        .generate(site)?;
    run("npm", &["run", "bundle"])?;
    println!("Ready. Run ./target/release/server");
    Ok(())
}
