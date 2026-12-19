// Incrusta el icono en el .exe (toolchain GNU de Windows).
fn main() {
    println!("cargo:rerun-if-changed=assets/starlight.ico");
    let var = |k| std::env::var(k).unwrap_or_default();
    if var("CARGO_CFG_TARGET_OS") == "windows" && var("CARGO_CFG_TARGET_ENV") == "gnu" {
        let obj = format!("{}/app.o", var("OUT_DIR"));
        let ok = std::process::Command::new("x86_64-w64-mingw32-windres")
            .args(["assets/app.rc", "-O", "coff", "-o", &obj]).status().is_ok_and(|s| s.success());
        if ok { println!("cargo:rustc-link-arg-bins={obj}"); }
    }
}
