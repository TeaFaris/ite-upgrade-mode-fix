// on Windows both exes get the icon, the version info and the manifest (common controls 6, sharp text
// on every DPI, no admin prompt)

use std::path::Path;

fn rc(dir: &Path, exe: &str, description: &str) -> String {
    let path = |p: &str| dir.join(p).to_string_lossy().replace('\\', "\\\\");
    let v = env!("CARGO_PKG_VERSION");
    let mut n: Vec<String> = v.split(['.', '-']).take(3).map(String::from).collect();
    n.push("0".into());
    let num = n.join(",");
    format!(
        r#"#pragma code_page(65001)
1 ICON "{ico}"
1 24 "{manifest}"
1 VERSIONINFO
FILEVERSION {num}
PRODUCTVERSION {num}
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904b0"
    BEGIN
      VALUE "FileDescription", "{description}"
      VALUE "FileVersion", "{v}"
      VALUE "InternalName", "{exe}"
      VALUE "OriginalFilename", "{exe}.exe"
      VALUE "ProductName", "itefix"
      VALUE "ProductVersion", "{v}"
      VALUE "LegalCopyright", "MIT License"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#,
        ico = path("tools/itefix.ico"),
        manifest = path("res/itefix.manifest"),
    )
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=tools/itefix.ico");
    println!("cargo:rerun-if-changed=res/itefix.manifest");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let out = Path::new(&std::env::var("OUT_DIR").unwrap()).to_path_buf();
    for (exe, description) in [("itefix", "itefix"), ("itefix-cli", "itefix (command line)")] {
        let file = out.join(format!("{exe}.rc"));
        std::fs::write(&file, rc(dir, exe, description)).unwrap();
        let r = embed_resource::compile_for(&file, [exe], embed_resource::NONE);
        match r.manifest_required() {
            Ok(()) => {}
            // a Linux machine without a resource compiler can still check the Windows code
            Err(e) if std::env::var_os("CI").is_none() => println!("cargo:warning=no resources in {exe}.exe: {e}"),
            Err(e) => panic!("resources for {exe}.exe: {e}"),
        }
    }
}
