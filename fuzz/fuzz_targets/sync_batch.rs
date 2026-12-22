#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(batch) = serde_json::from_slice::<Vec<nirapad_server::sync::ObservationIn>>(data) {
        let _ = nirapad_server::sync::validate_batch(&batch);
    }
});
