// Build the ANSND mixer from its attributed DSP source with no external tool.
#[path = "dsp/assembler.rs"]
mod assembler;

fn main() {
    let input = "dsp/dspmixer.s";
    println!("cargo:rerun-if-changed={input}");
    println!("cargo:rerun-if-changed=dsp/assembler.rs");
    let source = std::fs::read_to_string(input).expect("read DSP source");
    let bytes = assembler::assemble(&source).unwrap_or_else(|err| panic!("{input}:{err}"));
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR"));
    std::fs::write(out.join("dspmixer.bin"), bytes).expect("write DSP image");
}
