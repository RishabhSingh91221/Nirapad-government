"""Submits a prepared water-level CSV to the ingest API as a service identity.

This module never connects to a database. It posts the file, then checks that the server's
checksum matches the bytes it sent.
"""

import base64
import csv
import hashlib
import io
import os

import requests

HEADER = ["unit_code", "observed_on", "level_m"]
DATASET_CODE = "water_level_readings"
TOKEN_ENV = "NIRAPAD_SERVICE_TOKEN"


class SubmitError(Exception):
    """Raised when the upload is not possible or the server's response does not match."""


def build_csv(rows):
    buffer = io.StringIO()
    writer = csv.writer(buffer, lineterminator="\n")
    writer.writerow(HEADER)
    for row in rows:
        writer.writerow([row["unit_code"], row["observed_on"], row["level_m"]])
    return buffer.getvalue()


def checksum_hex(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def submit(base_url, rows, filename, token=None, session=None, timeout=30):
    """Uploads the rows and returns the server's JSON response."""
    token = token or os.environ.get(TOKEN_ENV)
    if not token:
        raise SubmitError(f"{TOKEN_ENV} is not set")
    data = build_csv(rows).encode("utf-8")
    body = {
        "filename": filename,
        "content_base64": base64.b64encode(data).decode("ascii"),
        "classification": "internal",
        "dataset_code": DATASET_CODE,
    }
    client = session or requests.Session()
    response = client.post(
        base_url.rstrip("/") + "/v1/uploads",
        json=body,
        headers={"Authorization": f"Bearer {token}", "x-nirapad-client": "native"},
        timeout=timeout,
    )
    if response.status_code not in (200, 201):
        raise SubmitError(f"upload refused: HTTP {response.status_code}")
    result = response.json()
    if result.get("sha256") != checksum_hex(data):
        raise SubmitError("server checksum does not match the bytes sent")
    return result
