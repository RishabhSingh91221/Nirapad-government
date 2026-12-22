//! End-to-end: every subsystem service path exercises domain rules.

use nirapad_domain::classification::DataClass;
use nirapad_domain::hazard::HazardState;
use nirapad_domain::hazard::ThresholdSet;
use nirapad_domain::index::{Component, IndexInput, WeightSet};
use nirapad_domain::subsystems::bhumi_netra::LandCoverSnapshot;
use nirapad_domain::subsystems::bhuskhalan::Susceptibility;
use nirapad_domain::subsystems::gamya::Facility;
use nirapad_domain::subsystems::gram_suchna::UnitProfile;
use nirapad_domain::subsystems::shahr_saans::UrbanObservation;
use nirapad_server::alerts::service::{AlertService, MemoryAlertStore};
use nirapad_server::citizen::service::{CitizenService, MemoryCitizenStore};
use nirapad_server::hazard::service::HazardStore;
use nirapad_server::hazard::service::{HazardService, MemoryHazardStore};
use nirapad_server::index_store::service::IndexStore;
use nirapad_server::index_store::service::{IndexService, MemoryIndexStore};
use nirapad_server::ingest::inspect::inspect_bytes;
use nirapad_server::ingest::publish::{publish_staged, PublishRequest};
use nirapad_server::ingest::store::IngestStore;
use nirapad_server::ingest::store::{MemoryIngestStore, StagedUpload, UploadStatus};
use nirapad_server::maps::package::{build_package_manifest, LayerProvenance};
use nirapad_server::maps::store::{MapStore, MemoryMapStore};
use nirapad_server::subsystems::bhumi_netra::BhumiNetraService;
use nirapad_server::subsystems::bhuskhalan::BhuskhalanService;
use nirapad_server::subsystems::gamya::GamyaService;
use nirapad_server::subsystems::gram_suchna::GramSuchnaService;
use nirapad_server::subsystems::gunavatta::GunavattaService;
use nirapad_server::subsystems::jalvayu::JalvayuService;
use nirapad_server::subsystems::pariksha::ParikshaService;
use nirapad_server::subsystems::prativedan::PrativedanService;
use nirapad_server::subsystems::registry::SubsystemRegistry;
use nirapad_server::subsystems::shahr_saans::ShahrSaansService;
use nirapad_server::subsystems::udbhav::UdbhavService;
use nirapad_server::subsystems::varsha_drishti::VarshaDrishtiService;

#[test]
fn all_nineteen_registered() {
    assert_eq!(SubsystemRegistry::count(), 19);
    assert!(!UdbhavService::kinds().is_empty());
}

#[tokio::test]
async fn e2e_analytical_pipeline() {
    // 1. Ingest CSV
    let csv = b"unit_code,level_m,observed_on\nU1,1.5,2024-06-01\n";
    let report = inspect_bytes(csv).unwrap();
    assert_eq!(report.row_count, 1);

    let ingest = MemoryIngestStore::new();
    let up = ingest
        .create_upload(StagedUpload {
            id: 0,
            uploader_id: 1,
            source_id: None,
            filename: "w.csv".into(),
            content_sha256: report.sha256_hex,
            byte_size: report.byte_size,
            status: UploadStatus::Staged,
            classification: DataClass::Internal,
            row_count: report.row_count,
        })
        .await
        .unwrap();
    ingest
        .record_upload_review(up.id, 2, "approved", "verified test import", 1_800_000_000)
        .await
        .unwrap();
    let published = publish_staged(
        &ingest,
        PublishRequest {
            upload_id: up.id,
            publisher_id: 2,
            is_data_steward: true,
        },
    )
    .await
    .unwrap();
    assert_eq!(published.status, UploadStatus::Published);

    // 2. Quality (GUNAVATTA) — clean data
    let gun = GunavattaService::new();
    let q = gun.assess_and_store(1, vec![], false).unwrap();
    assert!(!q.blocks_publish);

    // 3. VARSHA rainfall candidate
    let varsha = VarshaDrishtiService::new();
    let rain = varsha
        .ingest_grid(1, &[10.0, 20.0], 0, 3600, "gpm")
        .unwrap();
    assert!((rain.mean_mm - 15.0).abs() < 1e-9);

    // 4. BHUSKHALAN
    let bhus = BhuskhalanService::new();
    bhus.set_static(1, Susceptibility::High);
    assert!(bhus.evaluate(1, 100.0, 50.0).unwrap().rainfall_triggered);

    // 5. GAMYA
    let gamya = GamyaService::new();
    gamya.add_facility(Facility {
        id: 1,
        name: "PHC".into(),
        capacity: 40,
        serves_unit_ids: vec![1],
    });
    assert_eq!(gamya.gap(1, 50).gap, 10);

    // 6. GRAM-SUCHNA
    let gram = GramSuchnaService::new(10);
    gram.upsert(UnitProfile {
        unit_id: 1,
        population: 100,
        indicators: vec![("lit".into(), 0.7)],
    });
    assert!(!gram.get_published(1).unwrap().indicators[0].1.is_nan());

    // 7. BHUMI-NETRA
    let bhumi = BhumiNetraService::new();
    bhumi.put(LandCoverSnapshot {
        unit_id: 1,
        year: 2015,
        shares: vec![("crop".into(), 0.5)],
    });
    bhumi.put(LandCoverSnapshot {
        unit_id: 1,
        year: 2020,
        shares: vec![("crop".into(), 0.4)],
    });
    assert!(bhumi.change(1, 2015, 2020).is_some());

    // 8. SHAHR-SAANS
    let shahr = ShahrSaansService::new();
    let _ = shahr.record(UrbanObservation {
        unit_id: 1,
        heat_index_c: Some(30.0),
        waterlogging_verified: false,
        aqi: Some(50),
        observed_at_unix: 1,
    });

    // 9. JALVAYU
    let jal = JalvayuService::new();
    assert!(jal.add(1, "ssp245", 2050, 0.4, 0.05).is_some());

    // 10. SUCHAKANK index
    let idx = MemoryIndexStore::new();
    let weights = WeightSet {
        version: 0,
        weights: [
            (Component::ServiceAccess, 1.0 / 6.0),
            (Component::HazardExposure, 1.0 / 6.0),
            (Component::EnvironmentalQuality, 1.0 / 6.0),
            (Component::AgriculturalStability, 1.0 / 6.0),
            (Component::UrbanEnvironment, 1.0 / 6.0),
            (Component::ClimateVulnerability, 1.0 / 6.0),
        ],
    };
    let v = idx.create_version(weights, 1).await.unwrap();
    idx.approve_version(v.version, 2).await.unwrap();
    let inputs: Vec<_> = Component::ALL
        .iter()
        .map(|c| IndexInput {
            component: *c,
            score: Some(0.5),
        })
        .collect();
    let result = IndexService::compute(&idx, &inputs).await.unwrap();
    assert_eq!(result.coverage, 6);

    // 11. SAVDHAN hazard
    let haz = MemoryHazardStore::new();
    let ts = haz
        .propose_thresholds(
            ThresholdSet {
                version: 0,
                watch: 1.0,
                warning: 2.0,
                emergency: 3.0,
                hysteresis: 0.2,
            },
            1,
        )
        .await
        .unwrap();
    haz.approve_thresholds(ts.id, 2).await.unwrap();
    let (from, to) = HazardService::evaluate(&haz, 1, 2.5, 1000).await.unwrap();
    assert_eq!(from, HazardState::Normal);
    assert_eq!(to, HazardState::Warning);

    // 12. SANKHNAD shadow alert
    let alerts = MemoryAlertStore::new();
    let a = AlertService::create_draft(&alerts, 1, HazardState::Warning, 10)
        .await
        .unwrap();
    let a = AlertService::approve(&alerts, a.id, 20).await.unwrap();
    assert_eq!(a.state, nirapad_domain::alert::AlertState::ApprovedShadow);

    // 13. PARIKSHA
    let par = ParikshaService::new();
    let vr = par
        .validate(
            1,
            1,
            2,
            nirapad_domain::subsystems::pariksha::Counts::new(8, 1, 1, 10),
            true,
        )
        .unwrap();
    assert!(!vr.blocks_approval);
    assert!(par.can_approve_candidate(1));

    // 14. PRATIVEDAN export
    let doc = PrativedanService::export_csv(
        "water_level",
        1,
        &[vec!["U1".into(), "1.5".into()]],
        Some(&q),
    );
    assert!(doc.body.contains("CAVEAT"));

    // 15. NAKSHA
    let maps = MemoryMapStore::new();
    let layers = vec![LayerProvenance {
        layer_id: "hazard".into(),
        source_dataset_version: 1,
        data_timestamp_unix: 0,
        crs: "EPSG:4326".into(),
        legend: "h".into(),
        no_data_treatment: "hatched".into(),
    }];
    let m = build_package_manifest("p1", "D1", layers, "abc", 1000, 3600, true).unwrap();
    let pkg = maps.create(m).await.unwrap();
    assert_eq!(
        maps.publish(pkg.id).await.unwrap().manifest.status,
        nirapad_server::maps::package::PackageStatus::Published
    );

    // 16. Citizen
    let cit = MemoryCitizenStore::new();
    let r = CitizenService::submit(&cit, 1, 1, "flood", "seen water", 50)
        .await
        .unwrap();
    assert!(!r.review_priority);
}

#[test]
fn quality_blocks_bad_publish() {
    let gun = GunavattaService::new();
    let findings = (0..5)
        .map(|i| nirapad_domain::subsystems::gunavatta::QualityFinding {
            kind: nirapad_domain::subsystems::gunavatta::QualityFindingKind::MissingRequired,
            field: format!("f{i}"),
            row_hint: Some(i),
            message: "x".into(),
        })
        .collect();
    assert!(gun.assess_and_store(99, findings, false).is_err());
}
