"""Regenerate sample.gpkg, the GeoPackage fixture for crates/domain/src/geopackage.rs.

Usage: python3 make_sample_gpkg.py <output path>

The file is written by SQLite itself (Python's sqlite3 module). It uses 1 KB pages so that the
gpkg_contents B-tree has an interior page, one contents row overflows its page, and one schema row
(a wide CREATE TABLE) overflows too. The application id is the GeoPackage id, 0x47504B47.
"""
import os
import sqlite3
import sys

GPKG_APPLICATION_ID = 0x47504B47
LAYERS = 60
OVERFLOW_LAYER = 30
HINDI_LAYER = 59

out = sys.argv[1]
if os.path.exists(out):
    os.remove(out)
con = sqlite3.connect(out)
con.execute("PRAGMA page_size = 1024")
con.execute(f"PRAGMA application_id = {GPKG_APPLICATION_ID}")
con.execute("PRAGMA user_version = 10400")
con.executescript(
    """
    CREATE TABLE gpkg_spatial_ref_sys (
        srs_name TEXT NOT NULL, srs_id INTEGER PRIMARY KEY,
        organization TEXT NOT NULL, organization_coordsys_id INTEGER NOT NULL,
        definition TEXT NOT NULL, description TEXT);
    CREATE TABLE gpkg_contents (
        table_name TEXT NOT NULL PRIMARY KEY, data_type TEXT NOT NULL,
        identifier TEXT UNIQUE, description TEXT DEFAULT '',
        last_change DATETIME NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
        min_x DOUBLE, min_y DOUBLE, max_x DOUBLE, max_y DOUBLE, srs_id INTEGER);
    """
)
for i in range(LAYERS):
    name = f"layer_{i:03d}"
    con.execute(f"CREATE TABLE {name} (fid INTEGER PRIMARY KEY, geom BLOB, reading REAL)")
    con.execute(f"INSERT INTO {name} (geom, reading) VALUES (x'00', {i}.5)")
    identifier = "नदी स्तर" if i == HINDI_LAYER else f"Layer {i:03d}"
    description = "x" * 2500 if i == OVERFLOW_LAYER else f"Gauge layer {i}"
    con.execute(
        "INSERT INTO gpkg_contents (table_name, data_type, identifier, description, srs_id) "
        "VALUES (?, 'features', ?, ?, 4326)",
        (name, identifier, description),
    )
# A wide table whose CREATE TABLE text is longer than a 1 KB page can hold inline.
columns = ", ".join(f"measurement_column_with_a_long_name_{c:03d} REAL" for c in range(40))
con.execute(f"CREATE TABLE wide_table (fid INTEGER PRIMARY KEY, {columns})")
con.commit()
con.execute("VACUUM")
con.close()

check = sqlite3.connect(out)
print("integrity:", check.execute("PRAGMA integrity_check").fetchone()[0])
print("application_id:", hex(check.execute("PRAGMA application_id").fetchone()[0]))
print("contents rows:", check.execute("SELECT count(*) FROM gpkg_contents").fetchone()[0])
print("bytes:", os.path.getsize(out))
