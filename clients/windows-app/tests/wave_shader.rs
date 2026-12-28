//! `shaders/wave.hlsl`, `shaders/aurora.hlsl` and `shaders/ghost.hlsl` compile. With
//! `FREEFALL_WRITE_SHADER=1` this also writes the files that are built into the
//! app; tests in the files of the same name say when they are older than
//! the text.
//!
//! The bytes are not compared: each build of Windows has its own compiler.
#![cfg(windows)]

use windows::Win32::Graphics::Direct3D::Fxc::{
    D3DCOMPILE_OPTIMIZATION_LEVEL3, D3DCOMPILE_WARNINGS_ARE_ERRORS, D3DCompile,
};
use windows::Win32::Graphics::Direct3D::ID3DBlob;
use windows::core::{PCSTR, s};

const WAVE: &str = include_str!("../shaders/wave.hlsl");
const AURORA: &str = include_str!("../shaders/aurora.hlsl");
const GHOST: &str = include_str!("../shaders/ghost.hlsl");

fn bytes(blob: &ID3DBlob) -> Vec<u8> {
    // SAFETY: a live blob says where its bytes are and how many.
    unsafe { std::slice::from_raw_parts(blob.GetBufferPointer().cast(), blob.GetBufferSize()) }.to_vec()
}

fn compiled(text: &str, entry: PCSTR, target: PCSTR) -> Vec<u8> {
    let flags = D3DCOMPILE_OPTIMIZATION_LEVEL3 | D3DCOMPILE_WARNINGS_ARE_ERRORS;
    let (mut code, mut said) = (None, None);
    // SAFETY: text with its length and valid out pointers. It gets no file
    // name, so none is in the bytes.
    let done = unsafe {
        D3DCompile(
            text.as_ptr().cast(),
            text.len(),
            PCSTR::null(),
            None,
            None,
            entry,
            target,
            flags,
            0,
            &mut code,
            Some(&mut said),
        )
    };
    let said = said.map(|s| String::from_utf8_lossy(&bytes(&s)).into_owned());
    assert!(done.is_ok(), "{done:?} {said:?}");
    bytes(&code.unwrap())
}

#[test]
fn the_shaders_compile() {
    let built = [
        ("wave_vs.cso", compiled(WAVE, s!("vs"), s!("vs_4_0"))),
        ("wave_ps.cso", compiled(WAVE, s!("ps"), s!("ps_4_0"))),
        ("aurora_ps.cso", compiled(AURORA, s!("ps"), s!("ps_4_0"))),
        ("ghost_ps.cso", compiled(GHOST, s!("ps"), s!("ps_4_0"))),
    ];
    assert!(built.iter().all(|(_, b)| b.starts_with(b"DXBC")));
    // `1` for all of them, or the name of one.
    let wanted = std::env::var("FREEFALL_WRITE_SHADER").unwrap_or_default();
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("shaders");
    let writes = |name: &str| wanted == "1" || !wanted.is_empty() && name.starts_with(&wanted);
    for (name, bytes) in built.iter().filter(|(name, _)| writes(name)) {
        std::fs::write(folder.join(name), bytes).unwrap();
    }
    for (name, text) in [("wave.fnv", WAVE), ("aurora.fnv", AURORA), ("ghost.fnv", GHOST)] {
        if writes(name) {
            let sum = format!("{:016x}\n", freefall_windows_app::wave::sum(text));
            std::fs::write(folder.join(name), sum).unwrap();
        }
    }
}
