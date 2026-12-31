use std::{env, fs, path::PathBuf, process::Command};
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=app.manifest");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let bin = PathBuf::from(env::var_os("WindowsSdkDir").unwrap_or_else(|| {
        PathBuf::from(env::var_os("ProgramFiles(x86)").unwrap())
            .join("Windows Kits/10")
            .into_os_string()
    }))
    .join("bin");
    let rc = fs::read_dir(bin)
        .unwrap()
        .flatten()
        .map(|d| d.path().join("x64/rc.exe"))
        .filter(|p| p.is_file())
        .max()
        .expect("Windows SDK 리소스 컴파일러 필요");
    let icon = [
        "................",
        "....########....",
        "..############..",
        ".##.########.##.",
        ".##..######..##.",
        ".##...####...##.",
        ".##..........##.",
        ".#............#.",
        ".#...##..##...#.",
        ".#...##..##...#.",
        ".#.....++.....#.",
        ".##..........##.",
        ".###........###.",
        "..############..",
        "....########....",
        "................",
    ];
    let mut bytes = vec![0, 0, 1, 0, 1, 0, 32, 32, 0, 0, 1, 0, 32, 0];
    for n in [4264u32, 22, 40, 32, 64, 0x200001, 0, 4096, 0, 0, 0, 0] {
        bytes.extend(n.to_le_bytes())
    }
    for y in (0..32).rev() {
        for x in 0..32 {
            let c = icon[y / 2].as_bytes()[x / 2];
            bytes.extend(match c {
                b'#' => [93, 113, 8, 255],
                b'+' => [67, 141, 250, 255],
                _ if y > 5 && y < 26 && x > 4 && x < 27 => [244, 254, 255, 255],
                _ => [0; 4],
            });
        }
    }
    bytes.resize(22 + 4264, 0);
    fs::write(out.join("cat.ico"), bytes).unwrap();
    fs::copy("app.manifest", out.join("app.manifest")).unwrap();
    fs::write(
        out.join("app.rc"),
        "1 ICON \"cat.ico\"\n1 24 \"app.manifest\"\n",
    )
    .unwrap();
    let ok = Command::new(rc)
        .current_dir(&out)
        .args(["/nologo", "app.rc"])
        .status()
        .unwrap();
    assert!(ok.success());
    println!("cargo:rustc-link-arg=/MANIFEST:NO");
    println!("cargo:rustc-link-arg={}", out.join("app.res").display());
}
