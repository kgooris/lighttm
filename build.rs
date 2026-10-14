// Embeds the application manifest (through the MSVC linker) and the icon +
// version resources (compiled with the Windows SDK's rc.exe). No extra crates.

use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    // No requestedExecutionLevel: lets the user tick "Run this program as an
    // administrator" in the exe's Compatibility tab (a manifest level overrides
    // and disables that option). Safe for a 64-bit app: UAC file/registry
    // virtualization only applies to 32-bit processes.
    println!("cargo:rustc-link-arg-bins=/MANIFESTUAC:NO");
    println!(
        "cargo:rustc-link-arg-bins=/MANIFESTDEPENDENCY:type='win32' name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'"
    );
    resources();
}

fn rc_exe() -> Option<PathBuf> {
    let kits = PathBuf::from(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let mut versions: Vec<PathBuf> = std::fs::read_dir(&kits).ok()?.flatten().map(|e| e.path().join(r"x64\rc.exe")).filter(|p| p.exists()).collect();
    versions.sort();
    versions.pop()
}

fn resources() {
    println!("cargo:rerun-if-changed=assets/lighttm.ico");
    let root = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let version = env::var("CARGO_PKG_VERSION").unwrap();
    let mut nums: Vec<String> = version.split('.').map(|p| p.chars().take_while(char::is_ascii_digit).collect()).collect();
    nums.resize(4, "0".into());
    let numeric = nums.join(",");
    let icon = root.join("assets").join("lighttm.ico").display().to_string().replace('\\', "\\\\");
    let rc = format!(
        r#"1 ICON "{icon}"
1 VERSIONINFO
FILEVERSION {numeric}
PRODUCTVERSION {numeric}
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "CompanyName", "LightTM"
      VALUE "FileDescription", "LightTM"
      VALUE "FileVersion", "{version}"
      VALUE "InternalName", "lighttm"
      VALUE "OriginalFilename", "lighttm.exe"
      VALUE "ProductName", "LightTM"
      VALUE "ProductVersion", "{version}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#
    );
    let rc_path = out.join("lighttm.rc");
    let res_path = out.join("lighttm.res");
    std::fs::write(&rc_path, rc).unwrap();
    let Some(rc_exe) = rc_exe() else {
        println!("cargo:warning=rc.exe not found; building without icon and version info");
        return;
    };
    let status = Command::new(rc_exe).arg("/nologo").arg("/fo").arg(&res_path).arg(&rc_path).status().expect("run rc.exe");
    assert!(status.success(), "rc.exe failed");
    println!("cargo:rustc-link-arg-bins={}", res_path.display());
}
