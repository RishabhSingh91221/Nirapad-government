//! Pure container and header inspection for binary ingest formats.
//!
//! Reads only the bytes it is given. Nothing is decompressed here (the server inflates ZIP
//! entries with explicit size limits), nothing is allocated from a declared size without a
//! limit, and every offset is checked. Pixel and record data are not parsed.

use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Xlsx,
    Zip,
    Shapefile,
    GeoPackage,
    GeoTiff,
    NetCdfClassic,
    NetCdf4,
    Unknown,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum FormatError {
    #[error("input is truncated")]
    Truncated,
    #[error("zip has no end-of-central-directory record")]
    NoCentralDirectory,
    #[error("zip64 archives are not accepted")]
    Zip64Unsupported,
    #[error("too many entries")]
    TooManyEntries,
    #[error("zip central directory is malformed")]
    BadEntry,
    #[error("zip entry expands beyond the ratio limit")]
    ZipBomb,
    #[error("declared uncompressed size exceeds the limit")]
    TooLarge,
    #[error("{0} header is not valid")]
    BadHeader(&'static str),
    #[error("shapefile length field does not match the file size")]
    LengthMismatch,
    #[error("tiff directory offset is outside the file")]
    BadIfd,
    #[error("tiff image exceeds the pixel limit")]
    TooManyPixels,
    #[error("format is recognised but its detailed metadata is not parsed here")]
    NotParsed,
    #[error("geopackage has no gpkg_contents table")]
    NoContents,
}

/// Limits applied to ZIP-based containers (XLSX and similar).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ZipLimits {
    pub max_entries: usize,
    pub max_total_uncompressed: u64,
    pub max_ratio: u64,
}

pub const DEFAULT_ZIP_LIMITS: ZipLimits = ZipLimits {
    max_entries: 4096,
    max_total_uncompressed: 256 * 1024 * 1024,
    max_ratio: 100,
};

/// Pixel limit for GeoTIFF headers (16384 x 16384).
pub const MAX_GEOTIFF_PIXELS: u64 = 16_384 * 16_384;

/// Upper bound on entries in any NetCDF list (dimensions, attributes, variables).
const NC_LIST_MAX: u32 = 65_536;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZipEntry {
    pub name: String,
    pub method: u16,
    pub compressed: u64,
    pub uncompressed: u64,
    /// Offset of the entry's local file header inside the archive.
    pub local_offset: u64,
    /// Absolute path or a `..` component. Extractors must refuse these.
    pub suspicious_path: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ShapefileHeader {
    pub file_bytes: u64,
    pub version: i32,
    pub shape_type: i32,
    pub bbox: [f64; 4],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeoPackageHeader {
    pub page_size: u32,
    pub page_count: u32,
    pub application_id: u32,
    pub user_version: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeoTiffHeader {
    pub little_endian: bool,
    pub width: u32,
    pub height: u32,
    pub has_geokeys: bool,
    pub has_pixel_scale: bool,
    pub has_tiepoint: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetCdfHeader {
    pub version: u8,
    /// `None` when the file uses the streaming record marker.
    pub record_count: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NcDimension {
    pub name: String,
    /// `None` for the unlimited dimension.
    pub length: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NcVariable {
    pub name: String,
    pub nc_type: u32,
    pub dim_ids: Vec<u32>,
    pub attribute_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetCdfMetadata {
    pub version: u8,
    pub record_count: Option<u32>,
    pub dimensions: Vec<NcDimension>,
    pub global_attribute_count: usize,
    pub variables: Vec<NcVariable>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum FormatReport {
    Shapefile {
        header: ShapefileHeader,
        record_count: u32,
    },
    GeoPackage(GeoPackageHeader),
    GeoTiff(GeoTiffHeader),
    NetCdf(NetCdfMetadata),
    /// Sheet-level detail needs inflating, which the server does.
    Xlsx,
    Zip {
        entries: usize,
    },
    NetCdf4,
    Unknown,
}

const ZIP_LOCAL: u32 = 0x0403_4b50;
const ZIP_CENTRAL: u32 = 0x0201_4b50;
const ZIP_EOCD: u32 = 0x0605_4b50;
const GPKG_APPLICATION_ID: u32 = 0x4750_4b47;
const SHAPEFILE_CODE: i32 = 9994;
const SHAPEFILE_VERSION: i32 = 1000;
const SHAPE_TYPES: [i32; 14] = [0, 1, 3, 5, 8, 11, 13, 15, 18, 21, 23, 25, 28, 31];

fn off(a: usize, b: usize) -> Result<usize, FormatError> {
    a.checked_add(b).ok_or(FormatError::Truncated)
}

fn arr<const N: usize>(b: &[u8], o: usize) -> Option<[u8; N]> {
    b.get(o..o.checked_add(N)?)?.try_into().ok()
}

fn u16le(b: &[u8], o: usize) -> Option<u16> {
    arr::<2>(b, o).map(u16::from_le_bytes)
}
fn u32le(b: &[u8], o: usize) -> Option<u32> {
    arr::<4>(b, o).map(u32::from_le_bytes)
}
fn u64le(b: &[u8], o: usize) -> Option<u64> {
    arr::<8>(b, o).map(u64::from_le_bytes)
}
fn u16be(b: &[u8], o: usize) -> Option<u16> {
    arr::<2>(b, o).map(u16::from_be_bytes)
}
fn u32be(b: &[u8], o: usize) -> Option<u32> {
    arr::<4>(b, o).map(u32::from_be_bytes)
}

/// Identify a format from its leading bytes. ZIP archives are opened so that XLSX can be told
/// apart from other archives, which may return a ZIP error.
pub fn detect(b: &[u8]) -> Result<Format, FormatError> {
    if b.starts_with(b"PK\x03\x04") {
        let entries = zip_entries(b, &DEFAULT_ZIP_LIMITS)?;
        if entries.iter().any(|e| e.name == "xl/workbook.xml") {
            return Ok(Format::Xlsx);
        }
        return Ok(Format::Zip);
    }
    if b.starts_with(b"SQLite format 3\0") && u32be(b, 68) == Some(GPKG_APPLICATION_ID) {
        return Ok(Format::GeoPackage);
    }
    if u32be(b, 0).and_then(|v| i32::try_from(v).ok()) == Some(SHAPEFILE_CODE) {
        return Ok(Format::Shapefile);
    }
    if b.starts_with(b"II*\0") || b.starts_with(b"MM\0*") {
        return Ok(Format::GeoTiff);
    }
    if b.starts_with(b"CDF\x01") || b.starts_with(b"CDF\x02") || b.starts_with(b"CDF\x05") {
        return Ok(Format::NetCdfClassic);
    }
    if b.starts_with(b"\x89HDF\r\n\x1a\n") {
        return Ok(Format::NetCdf4);
    }
    Ok(Format::Unknown)
}

/// Full metadata for every format this module parses. NetCDF-4 (HDF5) is identified only.
pub fn inspect(b: &[u8]) -> Result<FormatReport, FormatError> {
    match detect(b)? {
        Format::Xlsx => Ok(FormatReport::Xlsx),
        Format::Zip => Ok(FormatReport::Zip {
            entries: zip_entries(b, &DEFAULT_ZIP_LIMITS)?.len(),
        }),
        Format::Shapefile => {
            let header = shapefile_header(b)?;
            let record_count = shapefile_records(b)?;
            Ok(FormatReport::Shapefile {
                header,
                record_count,
            })
        }
        Format::GeoPackage => Ok(FormatReport::GeoPackage(geopackage_header(b)?)),
        Format::GeoTiff => Ok(FormatReport::GeoTiff(geotiff_header(b)?)),
        Format::NetCdfClassic => Ok(FormatReport::NetCdf(netcdf_metadata(b)?)),
        Format::NetCdf4 => Ok(FormatReport::NetCdf4),
        Format::Unknown => Ok(FormatReport::Unknown),
    }
}

/// Read the ZIP central directory with entry-count, total-size and
/// compression-ratio limits. Nothing is decompressed.
pub fn zip_entries(b: &[u8], lim: &ZipLimits) -> Result<Vec<ZipEntry>, FormatError> {
    if b.len() < 22 {
        return Err(FormatError::NoCentralDirectory);
    }
    // The EOCD record is 22 bytes plus a comment of at most 65535 bytes.
    let floor = b.len().saturating_sub(22 + 65_535);
    let mut i = b.len() - 22;
    let eocd = loop {
        if u32le(b, i) == Some(ZIP_EOCD) {
            break i;
        }
        if i <= floor {
            return Err(FormatError::NoCentralDirectory);
        }
        i -= 1;
    };

    let count = u16le(b, off(eocd, 10)?).ok_or(FormatError::Truncated)?;
    let cd_size = u32le(b, off(eocd, 12)?).ok_or(FormatError::Truncated)?;
    let cd_off = u32le(b, off(eocd, 16)?).ok_or(FormatError::Truncated)?;
    if count == 0xFFFF || cd_size == 0xFFFF_FFFF || cd_off == 0xFFFF_FFFF {
        return Err(FormatError::Zip64Unsupported);
    }
    let count = usize::from(count);
    if count > lim.max_entries {
        return Err(FormatError::TooManyEntries);
    }
    let cd_off = usize::try_from(cd_off).map_err(|_| FormatError::BadEntry)?;
    let cd_size = usize::try_from(cd_size).map_err(|_| FormatError::BadEntry)?;
    let cd_end = off(cd_off, cd_size)?;
    if cd_end > eocd {
        return Err(FormatError::BadEntry);
    }

    let mut p = cd_off;
    let mut out = Vec::with_capacity(count);
    let mut total: u64 = 0;
    for _ in 0..count {
        if u32le(b, p) != Some(ZIP_CENTRAL) {
            return Err(FormatError::BadEntry);
        }
        let method = u16le(b, off(p, 10)?).ok_or(FormatError::BadEntry)?;
        let csize = u32le(b, off(p, 20)?).ok_or(FormatError::BadEntry)?;
        let usize_ = u32le(b, off(p, 24)?).ok_or(FormatError::BadEntry)?;
        let nlen = usize::from(u16le(b, off(p, 28)?).ok_or(FormatError::BadEntry)?);
        let xlen = usize::from(u16le(b, off(p, 30)?).ok_or(FormatError::BadEntry)?);
        let clen = usize::from(u16le(b, off(p, 32)?).ok_or(FormatError::BadEntry)?);
        let local = u32le(b, off(p, 42)?).ok_or(FormatError::BadEntry)?;
        if csize == 0xFFFF_FFFF || usize_ == 0xFFFF_FFFF || local == 0xFFFF_FFFF {
            return Err(FormatError::Zip64Unsupported);
        }

        let name_start = off(p, 46)?;
        let name_end = off(name_start, nlen)?;
        let raw = b.get(name_start..name_end).ok_or(FormatError::BadEntry)?;
        let name = String::from_utf8_lossy(raw).into_owned();
        let suspicious_path = name.starts_with('/')
            || name.starts_with('\\')
            || name.split(['/', '\\']).any(|part| part == "..");

        let csize = u64::from(csize);
        let usize_ = u64::from(usize_);
        // A stored-empty entry is fine. Any other entry that claims to expand more than
        // max_ratio times is refused before anything is inflated.
        if (csize == 0 && usize_ > 0) || (csize > 0 && usize_ / csize > lim.max_ratio) {
            return Err(FormatError::ZipBomb);
        }
        total = total.saturating_add(usize_);
        if total > lim.max_total_uncompressed {
            return Err(FormatError::TooLarge);
        }

        out.push(ZipEntry {
            name,
            method,
            compressed: csize,
            uncompressed: usize_,
            local_offset: u64::from(local),
            suspicious_path,
        });
        p = off(name_end, xlen + clen)?;
    }
    if u32le(b, 0) != Some(ZIP_LOCAL) {
        return Err(FormatError::BadHeader("zip"));
    }
    Ok(out)
}

/// The compressed bytes of one entry, borrowed from the archive. The caller inflates them with
/// its own output limit (method 0 is stored, method 8 is deflate).
pub fn zip_entry_bytes<'a>(b: &'a [u8], e: &ZipEntry) -> Result<&'a [u8], FormatError> {
    let local = usize::try_from(e.local_offset).map_err(|_| FormatError::BadEntry)?;
    if u32le(b, local) != Some(ZIP_LOCAL) {
        return Err(FormatError::BadEntry);
    }
    let nlen = usize::from(u16le(b, off(local, 26)?).ok_or(FormatError::BadEntry)?);
    let xlen = usize::from(u16le(b, off(local, 28)?).ok_or(FormatError::BadEntry)?);
    let start = off(off(off(local, 30)?, nlen)?, xlen)?;
    let csize = usize::try_from(e.compressed).map_err(|_| FormatError::BadEntry)?;
    let end = off(start, csize)?;
    b.get(start..end).ok_or(FormatError::Truncated)
}

/// Validate the 100-byte Shapefile main header. The declared length must match the file
/// exactly, because truncated uploads are the common case.
pub fn shapefile_header(b: &[u8]) -> Result<ShapefileHeader, FormatError> {
    if b.len() < 100 {
        return Err(FormatError::Truncated);
    }
    if u32be(b, 0).and_then(|v| i32::try_from(v).ok()) != Some(SHAPEFILE_CODE) {
        return Err(FormatError::BadHeader("shapefile"));
    }
    let words = u32be(b, 24).ok_or(FormatError::Truncated)?;
    let file_bytes = u64::from(words) * 2;
    if file_bytes != b.len() as u64 {
        return Err(FormatError::LengthMismatch);
    }
    let version = u32le(b, 28).ok_or(FormatError::Truncated)? as i32;
    if version != SHAPEFILE_VERSION {
        return Err(FormatError::BadHeader("shapefile"));
    }
    let shape_type = u32le(b, 32).ok_or(FormatError::Truncated)? as i32;
    if !SHAPE_TYPES.contains(&shape_type) {
        return Err(FormatError::BadHeader("shapefile"));
    }
    let mut bbox = [0.0_f64; 4];
    for (k, slot) in bbox.iter_mut().enumerate() {
        let raw = u64le(b, 36 + 8 * k).ok_or(FormatError::Truncated)?;
        let v = f64::from_bits(raw);
        if !v.is_finite() {
            return Err(FormatError::BadHeader("shapefile"));
        }
        *slot = v;
    }
    if bbox[0] > bbox[2] || bbox[1] > bbox[3] {
        return Err(FormatError::BadHeader("shapefile"));
    }
    Ok(ShapefileHeader {
        file_bytes,
        version,
        shape_type,
        bbox,
    })
}

/// Walk every record after the main header. Record numbers must run 1, 2, 3 and so on, each
/// record must fit in the file, and each record's shape type must be the header's type or null.
/// The records must end exactly at the end of the file.
pub fn shapefile_records(b: &[u8]) -> Result<u32, FormatError> {
    let header = shapefile_header(b)?;
    let mut p = 100usize;
    let mut expected: u32 = 1;
    let mut count: u32 = 0;
    while p < b.len() {
        let number = u32be(b, p).ok_or(FormatError::Truncated)?;
        let words = u32be(b, off(p, 4)?).ok_or(FormatError::Truncated)?;
        if number != expected {
            return Err(FormatError::BadHeader("shapefile"));
        }
        let len = usize::try_from(words)
            .map_err(|_| FormatError::Truncated)?
            .checked_mul(2)
            .ok_or(FormatError::Truncated)?;
        let start = off(p, 8)?;
        let end = off(start, len)?;
        if end > b.len() {
            return Err(FormatError::Truncated);
        }
        if len >= 4 {
            let st = u32le(b, start).ok_or(FormatError::Truncated)? as i32;
            if st != 0 && st != header.shape_type {
                return Err(FormatError::BadHeader("shapefile"));
            }
        }
        p = end;
        expected = expected.checked_add(1).ok_or(FormatError::TooManyEntries)?;
        count = count.checked_add(1).ok_or(FormatError::TooManyEntries)?;
    }
    Ok(count)
}

/// Validate the GeoPackage SQLite header and its application id.
pub fn geopackage_header(b: &[u8]) -> Result<GeoPackageHeader, FormatError> {
    if b.len() < 100 {
        return Err(FormatError::Truncated);
    }
    if !b.starts_with(b"SQLite format 3\0") {
        return Err(FormatError::BadHeader("geopackage"));
    }
    let raw_page = u32::from(u16be(b, 16).ok_or(FormatError::Truncated)?);
    // A stored value of 1 means 65536 bytes.
    let page_size = if raw_page == 1 { 65_536 } else { raw_page };
    if !page_size.is_power_of_two() || !(512..=65_536).contains(&page_size) {
        return Err(FormatError::BadHeader("geopackage"));
    }
    let page_count = u32be(b, 28).ok_or(FormatError::Truncated)?;
    let user_version = u32be(b, 60).ok_or(FormatError::Truncated)?;
    let application_id = u32be(b, 68).ok_or(FormatError::Truncated)?;
    if application_id != GPKG_APPLICATION_ID {
        return Err(FormatError::BadHeader("geopackage"));
    }
    Ok(GeoPackageHeader {
        page_size,
        page_count,
        application_id,
        user_version,
    })
}

/// Read the first IFD of a classic TIFF and report the GeoTIFF tags.
pub fn geotiff_header(b: &[u8]) -> Result<GeoTiffHeader, FormatError> {
    if b.len() < 8 {
        return Err(FormatError::Truncated);
    }
    let little = match b.get(0..2) {
        Some(b"II") => true,
        Some(b"MM") => false,
        _ => return Err(FormatError::BadHeader("geotiff")),
    };
    let rd16 = |o: usize| -> Option<u16> {
        let a = arr::<2>(b, o)?;
        Some(if little {
            u16::from_le_bytes(a)
        } else {
            u16::from_be_bytes(a)
        })
    };
    let rd32 = |o: usize| -> Option<u32> {
        let a = arr::<4>(b, o)?;
        Some(if little {
            u32::from_le_bytes(a)
        } else {
            u32::from_be_bytes(a)
        })
    };
    if rd16(2) != Some(42) {
        return Err(FormatError::BadHeader("geotiff"));
    }
    let ifd =
        usize::try_from(rd32(4).ok_or(FormatError::Truncated)?).map_err(|_| FormatError::BadIfd)?;
    let n = usize::from(rd16(ifd).ok_or(FormatError::BadIfd)?);
    if n == 0 || n > 512 {
        return Err(FormatError::BadHeader("geotiff"));
    }

    let mut width = None;
    let mut height = None;
    let mut out = GeoTiffHeader {
        little_endian: little,
        width: 0,
        height: 0,
        has_geokeys: false,
        has_pixel_scale: false,
        has_tiepoint: false,
    };
    for k in 0..n {
        let e = off(off(ifd, 2)?, 12 * k)?;
        let tag = rd16(e).ok_or(FormatError::BadIfd)?;
        let ty = rd16(off(e, 2)?).ok_or(FormatError::BadIfd)?;
        let value = match ty {
            3 => rd16(off(e, 8)?).map(u32::from),
            4 => rd32(off(e, 8)?),
            _ => None,
        };
        match tag {
            256 => width = value,
            257 => height = value,
            34735 => out.has_geokeys = true,
            33550 => out.has_pixel_scale = true,
            33922 => out.has_tiepoint = true,
            _ => {}
        }
    }
    let w = width.ok_or(FormatError::BadHeader("geotiff"))?;
    let h = height.ok_or(FormatError::BadHeader("geotiff"))?;
    if u64::from(w) * u64::from(h) > MAX_GEOTIFF_PIXELS {
        return Err(FormatError::TooManyPixels);
    }
    out.width = w;
    out.height = h;
    Ok(out)
}

/// Validate a NetCDF classic (CDF-1, CDF-2 or CDF-5) header.
pub fn netcdf_classic_header(b: &[u8]) -> Result<NetCdfHeader, FormatError> {
    if b.len() < 8 {
        return Err(FormatError::Truncated);
    }
    if !b.starts_with(b"CDF") {
        return Err(FormatError::BadHeader("netcdf"));
    }
    let version = b.get(3).copied().ok_or(FormatError::Truncated)?;
    if !matches!(version, 1 | 2 | 5) {
        return Err(FormatError::BadHeader("netcdf"));
    }
    let raw = u32be(b, 4).ok_or(FormatError::Truncated)?;
    let record_count = if raw == 0xFFFF_FFFF { None } else { Some(raw) };
    Ok(NetCdfHeader {
        version,
        record_count,
    })
}

/// Bounds-checked big-endian cursor over a NetCDF classic header.
struct Cur<'a> {
    b: &'a [u8],
    p: usize,
}

impl Cur<'_> {
    fn u32(&mut self) -> Result<u32, FormatError> {
        let v = u32be(self.b, self.p).ok_or(FormatError::Truncated)?;
        self.p = off(self.p, 4)?;
        Ok(v)
    }

    fn skip(&mut self, n: usize) -> Result<(), FormatError> {
        let end = off(self.p, n)?;
        if end > self.b.len() {
            return Err(FormatError::Truncated);
        }
        self.p = end;
        Ok(())
    }

    /// A padded name: u32 length, bytes, zero padding to a multiple of four.
    fn name(&mut self) -> Result<String, FormatError> {
        let n = usize::try_from(self.u32()?).map_err(|_| FormatError::Truncated)?;
        if n == 0 || n > 256 {
            return Err(FormatError::BadHeader("netcdf"));
        }
        let start = self.p;
        self.skip(n.div_ceil(4) * 4)?;
        let raw = self.b.get(start..start + n).ok_or(FormatError::Truncated)?;
        let s = std::str::from_utf8(raw).map_err(|_| FormatError::BadHeader("netcdf"))?;
        if s.contains('/') || s.contains('\0') {
            return Err(FormatError::BadHeader("netcdf"));
        }
        Ok(s.to_string())
    }
}

/// Byte size of one element of a NetCDF type in classic and CDF-5 files.
fn nc_type_size(t: u32) -> Option<usize> {
    match t {
        1 | 2 | 7 => Some(1),
        3 | 8 => Some(2),
        4 | 5 | 9 => Some(4),
        6 | 10 | 11 => Some(8),
        _ => None,
    }
}

/// Read a tagged list (dimensions, attributes or variables). An absent list is tag 0 with count 0.
fn nc_list<T>(
    c: &mut Cur<'_>,
    tag: u32,
    mut each: impl FnMut(&mut Cur<'_>) -> Result<T, FormatError>,
) -> Result<Vec<T>, FormatError> {
    let got = c.u32()?;
    let count = c.u32()?;
    if (got == 0 && count != 0) || (got != 0 && got != tag) {
        return Err(FormatError::BadHeader("netcdf"));
    }
    if count > NC_LIST_MAX {
        return Err(FormatError::TooManyEntries);
    }
    let mut out = Vec::new();
    for _ in 0..count {
        out.push(each(c)?);
    }
    Ok(out)
}

fn nc_attribute_list(c: &mut Cur<'_>) -> Result<usize, FormatError> {
    let attrs = nc_list(c, 0x0C, |c| {
        c.name()?;
        let ty = c.u32()?;
        let n = usize::try_from(c.u32()?).map_err(|_| FormatError::Truncated)?;
        let size = nc_type_size(ty).ok_or(FormatError::BadHeader("netcdf"))?;
        let bytes = n.checked_mul(size).ok_or(FormatError::Truncated)?;
        c.skip(bytes.div_ceil(4) * 4)
    })?;
    Ok(attrs.len())
}

/// Parse the dimension, attribute and variable lists of a NetCDF classic file (versions 1 and 2).
/// CDF-5 metadata is not parsed here and is refused.
pub fn netcdf_metadata(b: &[u8]) -> Result<NetCdfMetadata, FormatError> {
    let header = netcdf_classic_header(b)?;
    if header.version == 5 {
        return Err(FormatError::NotParsed);
    }
    let begin_width = if header.version == 1 { 4 } else { 8 };
    let mut c = Cur { b, p: 8 };

    let dimensions = nc_list(&mut c, 0x0A, |c| {
        let name = c.name()?;
        let len = c.u32()?;
        Ok(NcDimension {
            name,
            length: if len == 0 { None } else { Some(len) },
        })
    })?;
    let global_attribute_count = nc_attribute_list(&mut c)?;

    let variables = nc_list(&mut c, 0x0B, |c| {
        let name = c.name()?;
        let ndims = usize::try_from(c.u32()?).map_err(|_| FormatError::Truncated)?;
        if ndims > 1024 {
            return Err(FormatError::TooManyEntries);
        }
        let mut dim_ids = Vec::with_capacity(ndims);
        for _ in 0..ndims {
            let id = c.u32()?;
            if id as usize >= dimensions.len() {
                return Err(FormatError::BadHeader("netcdf"));
            }
            dim_ids.push(id);
        }
        let attribute_count = nc_attribute_list(c)?;
        let nc_type = c.u32()?;
        if nc_type_size(nc_type).is_none() || nc_type > 6 {
            return Err(FormatError::BadHeader("netcdf"));
        }
        let _vsize = c.u32()?;
        c.skip(begin_width)?;
        Ok(NcVariable {
            name,
            nc_type,
            dim_ids,
            attribute_count,
        })
    })?;

    Ok(NetCdfMetadata {
        version: header.version,
        record_count: header.record_count,
        dimensions,
        global_attribute_count,
        variables,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Build a stored (method 0) ZIP with the given entries. Each entry is
    /// (name, compressed size, uncompressed size) and carries no payload.
    fn zip(entries: &[(&str, u32, u32)]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&ZIP_LOCAL.to_le_bytes());
        out.extend_from_slice(&[0u8; 26]);
        let cd_off = out.len() as u32;
        for (name, csize, usize_) in entries {
            out.extend_from_slice(&ZIP_CENTRAL.to_le_bytes());
            out.extend_from_slice(&[0u8; 6]); // made by, needed version
            out.extend_from_slice(&0u16.to_le_bytes()); // method
            out.extend_from_slice(&[0u8; 8]); // time, date, crc
            out.extend_from_slice(&csize.to_le_bytes());
            out.extend_from_slice(&usize_.to_le_bytes());
            out.extend_from_slice(&(name.len() as u16).to_le_bytes());
            out.extend_from_slice(&[0u8; 8]); // extra, comment, disk, internal attrs
            out.extend_from_slice(&[0u8; 8]); // external attrs, local offset
            out.extend_from_slice(name.as_bytes());
        }
        let cd_size = out.len() as u32 - cd_off;
        out.extend_from_slice(&ZIP_EOCD.to_le_bytes());
        out.extend_from_slice(&[0u8; 4]);
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&cd_size.to_le_bytes());
        out.extend_from_slice(&cd_off.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    fn shapefile_bytes(shape_type: i32, bbox: [f64; 4], declared_extra: u32) -> Vec<u8> {
        let mut b = vec![0u8; 100];
        b[0..4].copy_from_slice(&9994i32.to_be_bytes());
        let words = (100 + declared_extra) / 2;
        b[24..28].copy_from_slice(&words.to_be_bytes());
        b[28..32].copy_from_slice(&1000i32.to_le_bytes());
        b[32..36].copy_from_slice(&shape_type.to_le_bytes());
        for (k, v) in bbox.iter().enumerate() {
            b[36 + 8 * k..44 + 8 * k].copy_from_slice(&v.to_le_bytes());
        }
        b.resize(b.len() + declared_extra as usize, 0);
        b
    }

    /// One Shapefile record: number, content length in words, then a point (type 1) body.
    fn shp_point_record(number: u32) -> Vec<u8> {
        let mut r = number.to_be_bytes().to_vec();
        r.extend_from_slice(&10u32.to_be_bytes()); // 20 content bytes = 10 words
        r.extend_from_slice(&1i32.to_le_bytes());
        r.extend_from_slice(&[0u8; 16]);
        r
    }

    #[test]
    fn detects_xlsx_by_workbook_entry() {
        let bytes = zip(&[
            ("[Content_Types].xml", 10, 100),
            ("xl/workbook.xml", 10, 100),
        ]);
        assert_eq!(detect(&bytes), Ok(Format::Xlsx));
    }

    #[test]
    fn plain_zip_is_not_xlsx() {
        let bytes = zip(&[("readme.txt", 10, 100)]);
        assert_eq!(detect(&bytes), Ok(Format::Zip));
    }

    #[test]
    fn zip_ratio_bomb_is_refused() {
        let bytes = zip(&[("xl/workbook.xml", 10, 2_000)]);
        assert_eq!(
            zip_entries(&bytes, &DEFAULT_ZIP_LIMITS),
            Err(FormatError::ZipBomb)
        );
    }

    #[test]
    fn zip_total_size_limit_is_enforced() {
        let lim = ZipLimits {
            max_entries: 10,
            max_total_uncompressed: 150,
            max_ratio: 100,
        };
        let bytes = zip(&[("a", 10, 100), ("b", 10, 100)]);
        assert_eq!(zip_entries(&bytes, &lim), Err(FormatError::TooLarge));
    }

    #[test]
    fn zip_entry_count_limit_is_enforced() {
        let lim = ZipLimits {
            max_entries: 1,
            max_total_uncompressed: 1 << 20,
            max_ratio: 100,
        };
        let bytes = zip(&[("a", 10, 10), ("b", 10, 10)]);
        assert_eq!(zip_entries(&bytes, &lim), Err(FormatError::TooManyEntries));
    }

    #[test]
    fn zip_flags_path_traversal() {
        let bytes = zip(&[("../evil.xml", 10, 10), ("/abs.xml", 10, 10)]);
        let entries = zip_entries(&bytes, &DEFAULT_ZIP_LIMITS).expect("valid zip");
        assert!(entries.iter().all(|e| e.suspicious_path));
    }

    #[test]
    fn zip_without_eocd_is_refused() {
        let mut bytes = zip(&[("a", 1, 1)]);
        bytes.truncate(40);
        assert!(zip_entries(&bytes, &DEFAULT_ZIP_LIMITS).is_err());
    }

    #[test]
    fn zip_entry_bytes_points_at_the_payload() {
        // Local header (30 bytes + name "a") followed by a 3-byte payload, then central
        // directory. Local offset is 0.
        let mut b = Vec::new();
        b.extend_from_slice(&ZIP_LOCAL.to_le_bytes());
        b.extend_from_slice(&[0u8; 22]);
        b.extend_from_slice(&1u16.to_le_bytes()); // name length at 26
        b.extend_from_slice(&0u16.to_le_bytes()); // extra length at 28
        b.extend_from_slice(b"a");
        b.extend_from_slice(b"xyz");
        let cd = b.len() as u32;
        b.extend_from_slice(&ZIP_CENTRAL.to_le_bytes());
        b.extend_from_slice(&[0u8; 16]); // made by, needed, flags, method, time, date, crc
        b.extend_from_slice(&3u32.to_le_bytes()); // compressed
        b.extend_from_slice(&3u32.to_le_bytes()); // uncompressed
        b.extend_from_slice(&1u16.to_le_bytes());
        b.extend_from_slice(&[0u8; 12]);
        b.extend_from_slice(&0u32.to_le_bytes()); // local offset
        b.extend_from_slice(b"a");
        let size = b.len() as u32 - cd;
        b.extend_from_slice(&ZIP_EOCD.to_le_bytes());
        b.extend_from_slice(&[0u8; 4]);
        b.extend_from_slice(&1u16.to_le_bytes());
        b.extend_from_slice(&1u16.to_le_bytes());
        b.extend_from_slice(&size.to_le_bytes());
        b.extend_from_slice(&cd.to_le_bytes());
        b.extend_from_slice(&0u16.to_le_bytes());
        let entries = zip_entries(&b, &DEFAULT_ZIP_LIMITS).expect("valid zip");
        assert_eq!(zip_entry_bytes(&b, &entries[0]), Ok(&b"xyz"[..]));
    }

    #[test]
    fn valid_shapefile_header_parses() {
        let b = shapefile_bytes(1, [0.0, 0.0, 10.0, 5.0], 0);
        let h = shapefile_header(&b).expect("valid");
        assert_eq!(h.shape_type, 1);
        assert_eq!(h.bbox, [0.0, 0.0, 10.0, 5.0]);
        assert_eq!(detect(&b), Ok(Format::Shapefile));
    }

    #[test]
    fn shapefile_length_mismatch_is_refused() {
        let mut b = shapefile_bytes(1, [0.0, 0.0, 1.0, 1.0], 0);
        b.extend_from_slice(&[0u8; 8]);
        assert_eq!(shapefile_header(&b), Err(FormatError::LengthMismatch));
    }

    #[test]
    fn shapefile_bad_shape_type_and_inverted_bbox_are_refused() {
        let b = shapefile_bytes(77, [0.0, 0.0, 1.0, 1.0], 0);
        assert!(shapefile_header(&b).is_err());
        let b = shapefile_bytes(1, [5.0, 0.0, 1.0, 1.0], 0);
        assert!(shapefile_header(&b).is_err());
    }

    #[test]
    fn shapefile_records_are_counted_and_checked() {
        let mut body = shp_point_record(1);
        body.extend(shp_point_record(2));
        let total = 100 + body.len() as u32;
        let mut b = shapefile_bytes(1, [0.0, 0.0, 1.0, 1.0], 0);
        b[24..28].copy_from_slice(&(total / 2).to_be_bytes());
        b.extend(body);
        assert_eq!(shapefile_records(&b), Ok(2));
        assert_eq!(
            inspect(&b).map(|r| matches!(
                r,
                FormatReport::Shapefile {
                    record_count: 2,
                    ..
                }
            )),
            Ok(true)
        );
    }

    #[test]
    fn shapefile_record_numbering_gap_is_refused() {
        let mut body = shp_point_record(1);
        body.extend(shp_point_record(3));
        let total = 100 + body.len() as u32;
        let mut b = shapefile_bytes(1, [0.0, 0.0, 1.0, 1.0], 0);
        b[24..28].copy_from_slice(&(total / 2).to_be_bytes());
        b.extend(body);
        assert!(shapefile_records(&b).is_err());
    }

    #[test]
    fn shapefile_wrong_record_type_is_refused() {
        let mut rec = shp_point_record(1);
        rec[8..12].copy_from_slice(&5i32.to_le_bytes()); // polygon inside a point file
        let total = 100 + rec.len() as u32;
        let mut b = shapefile_bytes(1, [0.0, 0.0, 1.0, 1.0], 0);
        b[24..28].copy_from_slice(&(total / 2).to_be_bytes());
        b.extend(rec);
        assert!(shapefile_records(&b).is_err());
    }

    fn gpkg_bytes(page_raw: u16, app: u32) -> Vec<u8> {
        let mut b = vec![0u8; 100];
        b[0..16].copy_from_slice(b"SQLite format 3\0");
        b[16..18].copy_from_slice(&page_raw.to_be_bytes());
        b[28..32].copy_from_slice(&3u32.to_be_bytes());
        b[60..64].copy_from_slice(&1u32.to_be_bytes());
        b[68..72].copy_from_slice(&app.to_be_bytes());
        b
    }

    #[test]
    fn geopackage_header_parses_and_maps_page_size_one() {
        let b = gpkg_bytes(1, GPKG_APPLICATION_ID);
        let h = geopackage_header(&b).expect("valid");
        assert_eq!(h.page_size, 65_536);
        assert_eq!(detect(&b), Ok(Format::GeoPackage));
    }

    #[test]
    fn plain_sqlite_is_not_geopackage() {
        let b = gpkg_bytes(4096, 0);
        assert!(geopackage_header(&b).is_err());
        assert_eq!(detect(&b), Ok(Format::Unknown));
    }

    #[test]
    fn geopackage_rejects_non_power_of_two_page() {
        let b = gpkg_bytes(3000, GPKG_APPLICATION_ID);
        assert!(geopackage_header(&b).is_err());
    }

    fn tiff_le(width: u32, height: u32, tags: &[u16]) -> Vec<u8> {
        let mut b = Vec::new();
        b.extend_from_slice(b"II*\0");
        b.extend_from_slice(&8u32.to_le_bytes());
        let mut entries: Vec<(u16, u16, u32)> = vec![(256, 4, width), (257, 4, height)];
        for t in tags {
            entries.push((*t, 3, 0));
        }
        b.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        for (tag, ty, val) in entries {
            b.extend_from_slice(&tag.to_le_bytes());
            b.extend_from_slice(&ty.to_le_bytes());
            b.extend_from_slice(&1u32.to_le_bytes());
            b.extend_from_slice(&val.to_le_bytes());
        }
        b.extend_from_slice(&0u32.to_le_bytes());
        b
    }

    #[test]
    fn geotiff_reads_dimensions_and_geo_tags() {
        let b = tiff_le(640, 480, &[34735, 33550]);
        let h = geotiff_header(&b).expect("valid");
        assert_eq!((h.width, h.height), (640, 480));
        assert!(h.has_geokeys && h.has_pixel_scale && !h.has_tiepoint);
        assert_eq!(detect(&b), Ok(Format::GeoTiff));
    }

    #[test]
    fn geotiff_pixel_limit_is_enforced() {
        let b = tiff_le(100_000, 100_000, &[]);
        assert_eq!(geotiff_header(&b), Err(FormatError::TooManyPixels));
    }

    #[test]
    fn geotiff_bad_ifd_offset_is_refused() {
        let mut b = tiff_le(1, 1, &[]);
        b[4..8].copy_from_slice(&0xFFFF_FFF0u32.to_le_bytes());
        assert_eq!(geotiff_header(&b), Err(FormatError::BadIfd));
    }

    fn nc_name(s: &str) -> Vec<u8> {
        let mut v = (s.len() as u32).to_be_bytes().to_vec();
        v.extend_from_slice(s.as_bytes());
        while v.len() % 4 != 0 {
            v.push(0);
        }
        v
    }

    /// dims: time (unlimited), x (3). global attrs: none. variable temp(time, x) double with one
    /// char attribute "units".
    fn netcdf_sample() -> Vec<u8> {
        let mut b = b"CDF\x01".to_vec();
        b.extend_from_slice(&0u32.to_be_bytes()); // numrecs
        b.extend_from_slice(&0x0Au32.to_be_bytes());
        b.extend_from_slice(&2u32.to_be_bytes());
        b.extend(nc_name("time"));
        b.extend_from_slice(&0u32.to_be_bytes());
        b.extend(nc_name("x"));
        b.extend_from_slice(&3u32.to_be_bytes());
        b.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 0]); // no global attributes
        b.extend_from_slice(&0x0Bu32.to_be_bytes());
        b.extend_from_slice(&1u32.to_be_bytes());
        b.extend(nc_name("temp"));
        b.extend_from_slice(&2u32.to_be_bytes());
        b.extend_from_slice(&0u32.to_be_bytes());
        b.extend_from_slice(&1u32.to_be_bytes());
        b.extend_from_slice(&0x0Cu32.to_be_bytes()); // attribute list
        b.extend_from_slice(&1u32.to_be_bytes());
        b.extend(nc_name("units"));
        b.extend_from_slice(&2u32.to_be_bytes()); // char
        b.extend_from_slice(&1u32.to_be_bytes());
        b.extend_from_slice(&[b'm', 0, 0, 0]);
        b.extend_from_slice(&6u32.to_be_bytes()); // double
        b.extend_from_slice(&24u32.to_be_bytes());
        b.extend_from_slice(&0u32.to_be_bytes()); // begin
        b
    }

    #[test]
    fn netcdf_metadata_lists_dimensions_and_variables() {
        let b = netcdf_sample();
        let m = netcdf_metadata(&b).expect("valid");
        assert_eq!(m.dimensions[0].length, None);
        assert_eq!(m.dimensions[1].length, Some(3));
        assert_eq!(m.variables.len(), 1);
        assert_eq!(m.variables[0].name, "temp");
        assert_eq!(m.variables[0].dim_ids, vec![0, 1]);
        assert_eq!(m.variables[0].attribute_count, 1);
        assert_eq!(m.variables[0].nc_type, 6);
        assert_eq!(m.global_attribute_count, 0);
    }

    #[test]
    fn netcdf_variable_with_unknown_dimension_is_refused() {
        let mut b = netcdf_sample();
        // Variable list tag, then count, name ("temp", 8 bytes), ndims, dimid0, dimid1.
        let tag = b
            .windows(4)
            .position(|w| w == 0x0Bu32.to_be_bytes())
            .expect("variable tag");
        let dimid1_last_byte = tag + 27;
        b[dimid1_last_byte] = 9;
        assert!(netcdf_metadata(&b).is_err());
    }

    #[test]
    fn netcdf_classic_versions_and_streaming_marker() {
        let mut b = b"CDF\x02".to_vec();
        b.extend_from_slice(&7u32.to_be_bytes());
        let h = netcdf_classic_header(&b).expect("valid");
        assert_eq!(h.version, 2);
        assert_eq!(h.record_count, Some(7));
        assert_eq!(detect(&b), Ok(Format::NetCdfClassic));

        let mut s = b"CDF\x01".to_vec();
        s.extend_from_slice(&0xFFFF_FFFFu32.to_be_bytes());
        assert_eq!(netcdf_classic_header(&s).expect("valid").record_count, None);
    }

    #[test]
    fn netcdf_unknown_version_is_refused() {
        assert!(netcdf_classic_header(b"CDF\x09\0\0\0\0").is_err());
    }

    #[test]
    fn netcdf4_is_identified_but_not_parsed_here() {
        let b = b"\x89HDF\r\n\x1a\n\0\0\0\0";
        assert_eq!(detect(b), Ok(Format::NetCdf4));
        assert_eq!(inspect(b), Ok(FormatReport::NetCdf4));
    }

    #[test]
    fn truncated_inputs_never_panic() {
        for n in 0..160 {
            let b = vec![0x50u8; n];
            let _ = detect(&b);
            let _ = inspect(&b);
            let _ = shapefile_records(&b);
            let _ = geopackage_header(&b);
            let _ = geotiff_header(&b);
            let _ = netcdf_metadata(&b);
        }
        let full = netcdf_sample();
        for n in 0..full.len() {
            let _ = netcdf_metadata(&full[..n]);
        }
    }
}
