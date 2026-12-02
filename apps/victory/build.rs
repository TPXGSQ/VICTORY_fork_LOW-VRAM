//! Windows' Direct3D 12 reads `D3D12SDKVersion` and `D3D12SDKPath` from the
//! host executable to load Microsoft's newer runtime from `D3D12\` beside it.
//! Windows 10 19045's own D3D12 stops at shader model 6.5, while translated
//! shaders need 6.6; without these exports the title is refused before its
//! first frame. The folder holds Agility SDK 1.614, so 614 is the right ask.
fn main() {
    match std::env::var("CARGO_CFG_TARGET_ENV").as_deref() {
        Ok("msvc") => {
            println!("cargo:rustc-link-arg-bins=/EXPORT:D3D12SDKVersion,DATA");
            println!("cargo:rustc-link-arg-bins=/EXPORT:D3D12SDKPath,DATA");
        }
        _ => {
            let out = std::env::var("OUT_DIR").expect("cargo sets OUT_DIR");
            let def = std::path::Path::new(&out).join("victory-exports.def");
            std::fs::write(&def, "EXPORTS\nD3D12SDKVersion DATA\nD3D12SDKPath DATA\n")
                .expect("the .def is written into OUT_DIR");
            println!("cargo:rustc-link-arg-bins={}", def.display());
        }
    }
}
