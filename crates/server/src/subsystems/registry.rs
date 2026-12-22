//! Catalogue of all 16 named subsystems and their implementation status.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubsystemId {
    // Analytical (9)
    Udbhav,
    GramSuchna,
    VarshaDrishti,
    BhuskhalanNigrani,
    Gamya,
    BhumiNetra,
    ShahrSaans,
    JalvayuAnuman,
    Suchakank,
    // Control (4)
    Savdhan,
    Sankhnad,
    Prativedan,
    Niyantran,
    // New (3)
    Gunavatta,
    Pariksha,
    Naksha,
}

impl SubsystemId {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Udbhav => "UDBHAV",
            Self::GramSuchna => "GRAM-SUCHNA",
            Self::VarshaDrishti => "VARSHA-DRISHTI",
            Self::BhuskhalanNigrani => "BHUSKHALAN-NIGRANI",
            Self::Gamya => "GAMYA",
            Self::BhumiNetra => "BHUMI-NETRA",
            Self::ShahrSaans => "SHAHR-SAANS",
            Self::JalvayuAnuman => "JALVAYU-ANUMAN",
            Self::Suchakank => "SUCHAKANK",
            Self::Savdhan => "SAVDHAN",
            Self::Sankhnad => "SANKHNAD",
            Self::Prativedan => "PRATIVEDAN",
            Self::Niyantran => "NIYANTRAN",
            Self::Gunavatta => "GUNAVATTA",
            Self::Pariksha => "PARIKSHA",
            Self::Naksha => "NAKSHA",
        }
    }
}

pub const SUBSYSTEMS: [SubsystemId; 16] = [
    SubsystemId::Udbhav,
    SubsystemId::GramSuchna,
    SubsystemId::VarshaDrishti,
    SubsystemId::BhuskhalanNigrani,
    SubsystemId::Gamya,
    SubsystemId::BhumiNetra,
    SubsystemId::ShahrSaans,
    SubsystemId::JalvayuAnuman,
    SubsystemId::Suchakank,
    SubsystemId::Savdhan,
    SubsystemId::Sankhnad,
    SubsystemId::Prativedan,
    SubsystemId::Niyantran,
    SubsystemId::Gunavatta,
    SubsystemId::Pariksha,
    SubsystemId::Naksha,
];

pub struct SubsystemRegistry;

impl SubsystemRegistry {
    pub fn all() -> &'static [SubsystemId] {
        &SUBSYSTEMS
    }

    pub fn count() -> usize {
        SUBSYSTEMS.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sixteen_subsystems() {
        assert_eq!(SubsystemRegistry::count(), 16);
        assert_eq!(SubsystemId::Naksha.as_str(), "NAKSHA");
    }
}
