//! `shaders/wave.hlsl` compiles. With `FREEFALL_WRITE_SHADER=1` this also
//! writes the files that are built into the app; a test in `src/wave.rs` says
//! when they are older than the text.
//!
//! The bytes are not compared: each build of Windows has its own compiler.
#![cfg(windows)]

use windows::Win32::Graphics::Direct3D::Fxc::{
    D3DCOMPILE_OPTIMIZATION_LEVEL3, D3DCOMPILE_WARNINGS_ARE_ERRORS, D3DCompile,
};
use windows::Win32::Graphics::Direct3D::ID3DBlob;
use windows::core::{PCSTR, s};

const TEXT: &str = include_str!("../shaders/wave.hlsl");

fn bytes(blob: &ID3DBlob) -> Vec<u8> {
    // SAFETY: a live blob says where its bytes are and how many.
    unsafe { std::slice::from_raw_parts(blob.GetBufferPointer().cast(), blob.GetBufferSize()) }.to_vec()
}

fn compiled(entry: PCSTR, target: PCSTR) -> Vec<u8> {
    let flags = D3DCOMPILE_OPTIMIZATION_LEVEL3 | D3DCOMPILE_WARNINGS_ARE_ERRORS;
    let (mut code, mut said) = (None, None);
    // SAFETY: text with its length and valid out pointers. It gets no file
    // name, so none is in the bytes.
    let done = unsafe {
        D3DCompile(
            TEXT.as_ptr().cast(),
            TEXT.len(),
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
fn the_shader_compiles() {
    let built = [compiled(s!("vs"), s!("vs_4_0")), compiled(s!("ps"), s!("ps_4_0"))];
    assert!(built.iter().all(|b| b.starts_with(b"DXBC")));
    if std::env::var("FREEFALL_WRITE_SHADER").as_deref() == Ok("1") {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("shaders");
        for (name, bytes) in ["wave_vs.cso", "wave_ps.cso"].into_iter().zip(&built) {
            std::fs::write(folder.join(name), bytes).unwrap();
        }
        let sum = format!("{:016x}\n", freefall_windows_app::wave::sum(TEXT));
        std::fs::write(folder.join("wave.fnv"), sum).unwrap();
    }
}
