import numpy as np
import pandas as pd
import pytest
import xarray as xr

from rainfall.extract import extract_unit_means


@pytest.fixture
def grid_file(tmp_path):
    # 2 days, 2x2 grid. Day 1 values 1,2,3,4 (mean 2.5); day 2 has NaN in one cell.
    times = pd.to_datetime(["2024-06-01", "2024-06-02"])
    values = np.array([[[1.0, 2.0], [3.0, 4.0]], [[np.nan, 2.0], [4.0, 6.0]]])
    ds = xr.Dataset(
        {"rain": (("time", "lat", "lon"), values)},
        coords={"time": times, "lat": [0.0, 1.0], "lon": [0.0, 1.0]},
    )
    path = tmp_path / "grid.nc"
    ds.to_netcdf(path)
    return path


def test_unit_mean_matches_hand_computation(grid_file):
    mask = xr.DataArray(
        [[True, True], [True, True]], dims=("lat", "lon"), coords={"lat": [0.0, 1.0], "lon": [0.0, 1.0]}
    )
    rows = extract_unit_means(grid_file, "rain", {"U1": mask})
    by_day = {r["observed_on"]: r["level_m"] for r in rows}
    assert by_day["2024-06-01"] == pytest.approx(2.5)
    # Day 2: (2 + 4 + 6) / 3, the NaN cell is skipped and not filled in.
    assert by_day["2024-06-02"] == pytest.approx(4.0)


def test_mask_limits_cells(grid_file):
    mask = xr.DataArray(
        [[True, False], [False, False]], dims=("lat", "lon"), coords={"lat": [0.0, 1.0], "lon": [0.0, 1.0]}
    )
    rows = extract_unit_means(grid_file, "rain", {"U2": mask})
    assert rows[0]["level_m"] == pytest.approx(1.0)
