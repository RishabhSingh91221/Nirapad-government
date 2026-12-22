//! Named NIRAPAD subsystems — orchestration services over domain rules.

pub mod bhumi_netra;
pub mod bhuskhalan;
pub mod gamya;
pub mod gram_suchna;
pub mod gunavatta;
pub mod jalvayu;
pub mod pariksha;
pub mod prativedan;
pub mod registry;
pub mod shahr_saans;
pub mod udbhav;
pub mod varsha_drishti;

pub use gunavatta::GunavattaService;
pub use pariksha::ParikshaService;
pub use prativedan::PrativedanService;
pub use registry::{SubsystemId, SubsystemRegistry, SUBSYSTEMS};
