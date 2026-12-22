import base64
import json
import threading
from http.server import BaseHTTPRequestHandler, HTTPServer

import pytest

from rainfall.submit import HEADER, SubmitError, build_csv, checksum_hex, submit


def start_server(status=201, sha_override=None):
    captured = {}

    class Handler(BaseHTTPRequestHandler):
        def do_POST(self):
            raw = self.rfile.read(int(self.headers["Content-Length"]))
            captured["path"] = self.path
            captured["auth"] = self.headers.get("Authorization")
            captured["raw"] = raw.decode("utf-8")
            body = json.loads(raw)
            payload = base64.b64decode(body["content_base64"])
            digest = sha_override or checksum_hex(payload)
            out = json.dumps({"id": 1, "status": "staged", "row_count": 2, "sha256": digest}).encode()
            self.send_response(status)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(out)))
            self.end_headers()
            self.wfile.write(out)

        def log_message(self, *args):
            pass

    server = HTTPServer(("127.0.0.1", 0), Handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server, captured


ROWS = [
    {"unit_code": "U1", "observed_on": "2024-06-01", "level_m": 1.5},
    {"unit_code": "U2", "observed_on": "2024-06-01", "level_m": 2.25},
]


def test_csv_has_schema_header_and_rows():
    lines = build_csv(ROWS).splitlines()
    assert lines[0] == ",".join(HEADER)
    assert lines[1] == "U1,2024-06-01,1.5"


def test_submit_sends_bearer_token_and_no_database_url():
    server, captured = start_server()
    try:
        result = submit(
            f"http://127.0.0.1:{server.server_port}", ROWS, "rain.csv", token="svc-token"
        )
    finally:
        server.shutdown()
    assert result["status"] == "staged"
    assert captured["path"] == "/v1/uploads"
    assert captured["auth"] == "Bearer svc-token"
    assert "postgres" not in captured["raw"].lower()


def test_submit_refuses_without_token(monkeypatch):
    monkeypatch.delenv("NIRAPAD_SERVICE_TOKEN", raising=False)
    with pytest.raises(SubmitError):
        submit("http://127.0.0.1:1", ROWS, "rain.csv")


def test_checksum_mismatch_is_refused():
    server, _ = start_server(sha_override="0" * 64)
    try:
        with pytest.raises(SubmitError):
            submit(f"http://127.0.0.1:{server.server_port}", ROWS, "rain.csv", token="t")
    finally:
        server.shutdown()


def test_refused_status_is_reported():
    server, _ = start_server(status=422)
    try:
        with pytest.raises(SubmitError, match="422"):
            submit(f"http://127.0.0.1:{server.server_port}", ROWS, "rain.csv", token="t")
    finally:
        server.shutdown()
