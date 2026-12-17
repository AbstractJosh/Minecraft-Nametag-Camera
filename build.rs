//! Fetches the face models (built into the exe) on first build and gives the exe its icon.

use std::path::Path;
use std::process::Command;

const ZOO: &str = "https://github.com/opencv/opencv_zoo/raw/main/models/";
const MODELS: [(&str, &str); 2] = [
    ("face_detection_yunet", "face_detection_yunet_2023mar.onnx"),
    ("face_recognition_sface", "face_recognition_sface_2021dec.onnx"),
];

fn main() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    for (folder, name) in MODELS {
        let path = here.join(name);
        println!("cargo:rerun-if-changed={name}");
        if path.exists() {
            continue;
        }
        let part = here.join(format!("{name}.part"));
        // curl ships with Windows 10 and 11
        let ok = Command::new("curl")
            .args(["-sSfL", "-o"])
            .arg(&part)
            .arg(format!("{ZOO}{folder}/{name}"))
            .status()
            .is_ok_and(|s| s.success());
        assert!(ok, "couldn't download {name}; put it next to Cargo.toml by hand");
        std::fs::rename(&part, &path).unwrap(); // never leave a half-downloaded model behind
    }

    println!("cargo:rerun-if-changed=icon.ico");
    let rc = Path::new(&std::env::var("OUT_DIR").unwrap()).join("app.rc");
    let icon = here.join("icon.ico").display().to_string().replace('\\', "/");
    std::fs::write(&rc, format!("1 ICON \"{icon}\"\n")).unwrap();
    embed_resource::compile(&rc, embed_resource::NONE).manifest_optional().unwrap();
}
