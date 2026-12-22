//! Catalogue of all 19 named subsystems.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubsystemId {
    // Foundational
    PehchaanKavach,
    LekhaKosh,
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
    // Field operations
    GramMitra,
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
            Self::PehchaanKavach => "PEHCHAAN-KAVACH",
            Self::LekhaKosh => "LEKHA-KOSH",
            Self::Udbhav => "UDBHAV",
            Self::GramSuchna => "GRAM-SUCHNA",
            Self::VarshaDrishti => "VARSHA-DRISHTI",
            Self::BhuskhalanNigrani => "BHUSKHALAN-NIGRANI",
            Self::Gamya => "GAMYA",
            Self::BhumiNetra => "BHUMI-NETRA",
            Self::ShahrSaans => "SHAHR-SAANS",
            Self::JalvayuAnuman => "JALVAYU-ANUMAN",
            Self::Suchakank => "SUCHAKANK",
            Self::GramMitra => "GRAM-MITRA",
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

pub const SUBSYSTEMS: [SubsystemId; 19] = [
    SubsystemId::PehchaanKavach,
    SubsystemId::LekhaKosh,
    SubsystemId::Udbhav,
    SubsystemId::GramSuchna,
    SubsystemId::VarshaDrishti,
    SubsystemId::BhuskhalanNigrani,
    SubsystemId::Gamya,
    SubsystemId::BhumiNetra,
    SubsystemId::ShahrSaans,
    SubsystemId::JalvayuAnuman,
    SubsystemId::Suchakank,
    SubsystemId::GramMitra,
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
    fn all_nineteen_architecture_subsystems_are_registered() {
        let names: Vec<_> = SubsystemRegistry::all()
            .iter()
            .map(|id| id.as_str())
            .collect();
        assert_eq!(SubsystemRegistry::count(), 19);
        assert_eq!(
            names,
            vec![
                "PEHCHAAN-KAVACH",
                "LEKHA-KOSH",
                "UDBHAV",
                "GRAM-SUCHNA",
                "VARSHA-DRISHTI",
                "BHUSKHALAN-NIGRANI",
                "GAMYA",
                "BHUMI-NETRA",
                "SHAHR-SAANS",
                "JALVAYU-ANUMAN",
                "SUCHAKANK",
                "GRAM-MITRA",
                "SAVDHAN",
                "SANKHNAD",
                "PRATIVEDAN",
                "NIYANTRAN",
                "GUNAVATTA",
                "PARIKSHA",
                "NAKSHA",
            ]
        );
        assert_eq!(SubsystemId::Naksha.as_str(), "NAKSHA");
    }
}
