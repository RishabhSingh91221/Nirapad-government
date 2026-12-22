#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let _ = nirapad_server::ingest::inspect_bytes(data);
});
