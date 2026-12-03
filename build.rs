use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    println!("cargo:rerun-if-changed=assets/batten.rc");
    println!("cargo:rerun-if-changed=assets/batten.ico");
    println!("cargo:rerun-if-changed=assets/batten.manifest");
    println!("cargo:rerun-if-changed=Cargo.toml");
    println!("cargo:rerun-if-env-changed=WINDRES");

    let manifest_dir =
        PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("missing Cargo manifest directory"));
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("missing Cargo output directory"));
    let resource = out_dir.join("batten.rc");
    let icon_resource = fs::read_to_string(manifest_dir.join("assets/batten.rc"))
        .expect("could not read the Batten icon resource");
    let version = env!("CARGO_PKG_VERSION");
    let major = env!("CARGO_PKG_VERSION_MAJOR");
    let minor = env!("CARGO_PKG_VERSION_MINOR");
    let patch = env!("CARGO_PKG_VERSION_PATCH");
    let windows_version = format!("{major}, {minor}, {patch}, 0");
    fs::write(
        &resource,
        format!(
            r#"{icon_resource}
1 VERSIONINFO
FILEVERSION {windows_version}
PRODUCTVERSION {windows_version}
FILEFLAGSMASK 0x3fL
FILEFLAGS 0
FILEOS 0x00040004L
FILETYPE 0x1L
FILESUBTYPE 0
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904B0"
        BEGIN
            VALUE "FileDescription", "Batten\0"
            VALUE "FileVersion", "{version}\0"
            VALUE "ProductName", "Batten\0"
            VALUE "ProductVersion", "{version}\0"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x0409, 1200
    END
END
"#
        ),
    )
    .expect("could not write the Batten Windows resource");

    let output = if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        let output = out_dir.join("batten.res");
        let status = Command::new("rc.exe")
            .args(["/nologo", "/I"])
            .arg(&manifest_dir)
            .arg("/fo")
            .arg(&output)
            .arg(&resource)
            .status()
            .expect("could not run rc.exe to compile the Batten Windows resource");
        assert!(
            status.success(),
            "rc.exe failed to compile the Batten Windows resource"
        );
        output
    } else {
        let output = out_dir.join("batten-resource.o");
        let windres = env::var_os("WINDRES").unwrap_or_else(|| "windres".into());
        let status = Command::new(windres)
            .arg("--include-dir")
            .arg(&manifest_dir)
            .arg("--input")
            .arg(&resource)
            .args(["--output-format", "coff", "--output"])
            .arg(&output)
            .status()
            .expect("could not run windres to compile the Batten Windows resource");
        assert!(
            status.success(),
            "windres failed to compile the Batten Windows resource"
        );
        output
    };
    println!("cargo:rustc-link-arg-bin=batten={}", output.display());
}
