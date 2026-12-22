//! Subsystem catalogue and compute endpoints (Phase 0 shadow).

use axum::Json;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

use crate::error::ApiError;
use crate::http::shadow_banner;
use crate::subsystems::bhumi_netra::BhumiNetraService;
use crate::subsystems::bhuskhalan::BhuskhalanService;
use crate::subsystems::gamya::GamyaService;
use crate::subsystems::gram_suchna::GramSuchnaService;
use crate::subsystems::gunavatta::GunavattaService;
use crate::subsystems::jalvayu::JalvayuService;
use crate::subsystems::pariksha::ParikshaService;
use crate::subsystems::prativedan::PrativedanService;
use crate::subsystems::registry::{SubsystemId, SubsystemRegistry};
use crate::subsystems::shahr_saans::ShahrSaansService;
use crate::subsystems::udbhav::UdbhavService;
use crate::subsystems::varsha_drishti::VarshaDrishtiService;
use nirapad_domain::subsystems::bhumi_netra::LandCoverSnapshot;
use nirapad_domain::subsystems::bhuskhalan::Susceptibility;
use nirapad_domain::subsystems::gamya::Facility;
use nirapad_domain::subsystems::gram_suchna::UnitProfile;
use nirapad_domain::subsystems::gunavatta::{QualityFinding, QualityFindingKind};
use nirapad_domain::subsystems::shahr_saans::UrbanObservation;

#[derive(Clone)]
pub struct SubsystemsState {
    pub varsha: Arc<VarshaDrishtiService>,
    pub bhuskhalan: Arc<BhuskhalanService>,
    pub gamya: Arc<GamyaService>,
    pub gram: Arc<GramSuchnaService>,
    pub bhumi: Arc<BhumiNetraService>,
    pub shahr: Arc<ShahrSaansService>,
    pub jalvayu: Arc<JalvayuService>,
    pub gunavatta: Arc<GunavattaService>,
    pub pariksha: Arc<ParikshaService>,
}

impl Default for SubsystemsState {
    fn default() -> Self {
        Self {
            varsha: Arc::new(VarshaDrishtiService::new()),
            bhuskhalan: Arc::new(BhuskhalanService::new()),
            gamya: Arc::new(GamyaService::new()),
            gram: Arc::new(GramSuchnaService::new(10)),
            bhumi: Arc::new(BhumiNetraService::new()),
            shahr: Arc::new(ShahrSaansService::new()),
            jalvayu: Arc::new(JalvayuService::new()),
            gunavatta: Arc::new(GunavattaService::new()),
            pariksha: Arc::new(ParikshaService::new()),
        }
    }
}

#[derive(Serialize)]
pub struct SubsystemInfo {
    pub id: String,
    pub group: String,
}

#[derive(Serialize)]
pub struct CatalogueResponse {
    pub count: usize,
    pub subsystems: Vec<SubsystemInfo>,
    pub dataset_kinds: serde_json::Value,
    pub shadow: serde_json::Value,
}

fn group(id: SubsystemId) -> &'static str {
    match id {
        SubsystemId::GramMitra => "field",
        SubsystemId::Udbhav
        | SubsystemId::GramSuchna
        | SubsystemId::VarshaDrishti
        | SubsystemId::BhuskhalanNigrani
        | SubsystemId::Gamya
        | SubsystemId::BhumiNetra
        | SubsystemId::ShahrSaans
        | SubsystemId::JalvayuAnuman
        | SubsystemId::Suchakank => "analytical",
        SubsystemId::Savdhan
        | SubsystemId::Sankhnad
        | SubsystemId::Prativedan
        | SubsystemId::Niyantran => "control",
        SubsystemId::PehchaanKavach
        | SubsystemId::LekhaKosh
        | SubsystemId::Gunavatta
        | SubsystemId::Pariksha
        | SubsystemId::Naksha => "platform",
    }
}

pub async fn catalogue() -> Json<CatalogueResponse> {
    let subsystems = SubsystemRegistry::all()
        .iter()
        .map(|id| SubsystemInfo {
            id: id.as_str().into(),
            group: group(*id).into(),
        })
        .collect();
    let kinds: Vec<_> = UdbhavService::kinds()
        .into_iter()
        .map(|k| {
            serde_json::json!({
                "code": k.code,
                "description": k.description,
                "required_columns": k.required_columns,
            })
        })
        .collect();
    Json(CatalogueResponse {
        count: SubsystemRegistry::count(),
        subsystems,
        dataset_kinds: serde_json::Value::Array(kinds),
        shadow: shadow_banner(),
    })
}

#[derive(Deserialize)]
pub struct RainfallReq {
    pub unit_id: i64,
    pub cells: Vec<f64>,
    pub start: i64,
    pub end: i64,
    #[serde(default = "default_src")]
    pub source: String,
}
fn default_src() -> String {
    "varsha".into()
}

pub async fn varsha_ingest(
    axum::Extension(st): axum::Extension<SubsystemsState>,
    Json(body): Json<RainfallReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let c = st
        .varsha
        .ingest_grid(
            body.unit_id,
            &body.cells,
            body.start,
            body.end,
            &body.source,
        )
        .ok_or(ApiError::BadRequest("empty cells".into()))?;
    Ok(Json(serde_json::json!({
        "unit_id": c.unit_id,
        "mean_mm": c.mean_mm,
        "source": c.source,
        "shadow": shadow_banner(),
    })))
}

#[derive(Deserialize)]
pub struct BhuskhalanStaticReq {
    pub unit_id: i64,
    pub class: String,
}

pub async fn bhuskhalan_set_static(
    axum::Extension(st): axum::Extension<SubsystemsState>,
    Json(body): Json<BhuskhalanStaticReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let class = match body.class.as_str() {
        "low" => Susceptibility::Low,
        "moderate" => Susceptibility::Moderate,
        "high" => Susceptibility::High,
        "very_high" => Susceptibility::VeryHigh,
        _ => return Err(ApiError::BadRequest("invalid class".into())),
    };
    st.bhuskhalan.set_static(body.unit_id, class);
    Ok(Json(
        serde_json::json!({ "ok": true, "shadow": shadow_banner() }),
    ))
}

#[derive(Deserialize)]
pub struct BhuskhalanEvalReq {
    pub unit_id: i64,
    pub rainfall_mm_24h: f64,
    pub trigger_threshold_mm: f64,
}

pub async fn bhuskhalan_eval(
    axum::Extension(st): axum::Extension<SubsystemsState>,
    Json(body): Json<BhuskhalanEvalReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let a = st
        .bhuskhalan
        .evaluate(
            body.unit_id,
            body.rainfall_mm_24h,
            body.trigger_threshold_mm,
        )
        .ok_or(ApiError::NotFound)?;
    Ok(Json(serde_json::json!({
        "unit_id": a.unit_id,
        "rainfall_triggered": a.rainfall_triggered,
        "static_class": format!("{:?}", a.static_class),
        "shadow": shadow_banner(),
    })))
}

#[derive(Deserialize)]
pub struct FacilityReq {
    pub id: i64,
    pub name: String,
    pub capacity: u32,
    pub serves_unit_ids: Vec<i64>,
}

pub async fn gamya_add_facility(
    axum::Extension(st): axum::Extension<SubsystemsState>,
    Json(body): Json<FacilityReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    st.gamya.add_facility(Facility {
        id: body.id,
        name: body.name,
        capacity: body.capacity,
        serves_unit_ids: body.serves_unit_ids,
    });
    Ok(Json(
        serde_json::json!({ "ok": true, "shadow": shadow_banner() }),
    ))
}

#[derive(Deserialize)]
pub struct GapReq {
    pub unit_id: i64,
    pub demand: u32,
}

pub async fn gamya_gap(
    axum::Extension(st): axum::Extension<SubsystemsState>,
    Json(body): Json<GapReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let g = st.gamya.gap(body.unit_id, body.demand);
    Ok(Json(serde_json::json!({
        "unit_id": g.unit_id,
        "demand": g.demand,
        "capacity": g.capacity,
        "gap": g.gap,
        "shadow": shadow_banner(),
    })))
}

#[derive(Deserialize)]
pub struct ProfileReq {
    pub unit_id: i64,
    pub population: u32,
    pub indicators: Vec<(String, f64)>,
}

pub async fn gram_upsert(
    axum::Extension(st): axum::Extension<SubsystemsState>,
    Json(body): Json<ProfileReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    st.gram.upsert(UnitProfile {
        unit_id: body.unit_id,
        population: body.population,
        indicators: body.indicators,
    });
    let pubd = st
        .gram
        .get_published(body.unit_id)
        .ok_or(ApiError::Internal)?;
    Ok(Json(serde_json::json!({
        "unit_id": pubd.unit_id,
        "population": pubd.population,
        "indicators": pubd.indicators.iter().map(|(k,v)| {
            if v.is_nan() {
                serde_json::json!([k, null])
            } else {
                serde_json::json!([k, v])
            }
        }).collect::<Vec<_>>(),
        "shadow": shadow_banner(),
    })))
}

#[derive(Deserialize)]
pub struct LandCoverReq {
    pub unit_id: i64,
    pub year: i32,
    pub shares: Vec<(String, f64)>,
}

pub async fn bhumi_put(
    axum::Extension(st): axum::Extension<SubsystemsState>,
    Json(body): Json<LandCoverReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    st.bhumi.put(LandCoverSnapshot {
        unit_id: body.unit_id,
        year: body.year,
        shares: body.shares,
    });
    Ok(Json(
        serde_json::json!({ "ok": true, "shadow": shadow_banner() }),
    ))
}

#[derive(Deserialize)]
pub struct LandCoverChangeReq {
    pub unit_id: i64,
    pub from_year: i32,
    pub to_year: i32,
}

pub async fn bhumi_change(
    axum::Extension(st): axum::Extension<SubsystemsState>,
    Json(body): Json<LandCoverChangeReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let c = st
        .bhumi
        .change(body.unit_id, body.from_year, body.to_year)
        .ok_or(ApiError::NotFound)?;
    Ok(Json(serde_json::json!({
        "unit_id": c.unit_id,
        "from_year": c.from_year,
        "to_year": c.to_year,
        "deltas": c.deltas,
        "shadow": shadow_banner(),
    })))
}

#[derive(Deserialize)]
pub struct UrbanReq {
    pub unit_id: i64,
    pub heat_index_c: Option<f64>,
    pub waterlogging_verified: bool,
    pub aqi: Option<u32>,
    pub observed_at_unix: i64,
}

pub async fn shahr_record(
    axum::Extension(st): axum::Extension<SubsystemsState>,
    Json(body): Json<UrbanReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let stress = st.shahr.record(UrbanObservation {
        unit_id: body.unit_id,
        heat_index_c: body.heat_index_c,
        waterlogging_verified: body.waterlogging_verified,
        aqi: body.aqi,
        observed_at_unix: body.observed_at_unix,
    });
    Ok(Json(serde_json::json!({
        "stress": format!("{:?}", stress),
        "shadow": shadow_banner(),
    })))
}

#[derive(Deserialize)]
pub struct ClimateReq {
    pub unit_id: i64,
    pub scenario: String,
    pub horizon_year: i32,
    pub exposure_index: f64,
    pub uncertainty: f64,
}

pub async fn jalvayu_add(
    axum::Extension(st): axum::Extension<SubsystemsState>,
    Json(body): Json<ClimateReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let p = st
        .jalvayu
        .add(
            body.unit_id,
            &body.scenario,
            body.horizon_year,
            body.exposure_index,
            body.uncertainty,
        )
        .ok_or(ApiError::BadRequest("invalid exposure/uncertainty".into()))?;
    Ok(Json(serde_json::json!({
        "unit_id": p.unit_id,
        "scenario": p.scenario,
        "exposure_index": p.exposure_index,
        "uncertainty": p.uncertainty,
        "shadow": shadow_banner(),
    })))
}

#[derive(Deserialize)]
pub struct QualityReq {
    pub dataset_version: i64,
    pub finding_count: usize,
    pub exception: bool,
}

pub async fn gunavatta_assess(
    axum::Extension(st): axum::Extension<SubsystemsState>,
    Json(body): Json<QualityReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let findings: Vec<_> = (0..body.finding_count)
        .map(|i| QualityFinding {
            kind: QualityFindingKind::MissingRequired,
            field: format!("f{i}"),
            row_hint: Some(i),
            message: "missing".into(),
        })
        .collect();
    match st
        .gunavatta
        .assess_and_store(body.dataset_version, findings, body.exception)
    {
        Ok(r) => Ok(Json(serde_json::json!({
            "score": r.score,
            "blocks_publish": r.blocks_publish,
            "shadow": shadow_banner(),
        }))),
        Err(_) => Err(ApiError::Conflict),
    }
}

#[derive(Deserialize)]
pub struct ValidateReq {
    pub candidate_version: i64,
    pub proposer_id: i64,
    pub producer_id: i64,
    pub hits: u32,
    pub false_alarms: u32,
    pub misses: u32,
    pub sample_size: u32,
    pub ground_truth: bool,
}

pub async fn pariksha_validate(
    axum::Extension(st): axum::Extension<SubsystemsState>,
    Json(body): Json<ValidateReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let r = st
        .pariksha
        .validate(
            body.candidate_version,
            body.proposer_id,
            body.producer_id,
            nirapad_domain::subsystems::pariksha::Counts::new(
                body.hits,
                body.false_alarms,
                body.misses,
                body.sample_size,
            ),
            body.ground_truth,
        )
        .map_err(|_| ApiError::Forbidden)?;
    Ok(Json(serde_json::json!({
        "blocks_approval": r.blocks_approval,
        "ground_truth_available": r.metrics.ground_truth_available,
        "hit_rate": r.metrics.hit_rate,
        "shadow": shadow_banner(),
    })))
}

#[derive(Deserialize)]
pub struct ExportReq {
    pub dataset_code: String,
    pub version: i64,
    pub rows: Vec<Vec<String>>,
}

pub async fn prativedan_export(
    Json(body): Json<ExportReq>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let doc = PrativedanService::export_csv(&body.dataset_code, body.version, &body.rows, None);
    Ok(Json(serde_json::json!({
        "format": doc.format,
        "caveat": doc.caveat,
        "body": doc.body,
        "shadow": shadow_banner(),
    })))
}
