"""VARSHA-DRISHTI extraction: unit means from a gridded rainfall or level product.

Pure helpers plus one reader for netCDF. Nothing here writes hazard state or touches a database.
Missing cells are skipped; a day with no valid cell produces no row. No value is filled in.
"""


def mean_over_mask(values):
    vals = [v for v in values if v is not None]
    if not vals:
        return None
    return sum(vals) / len(vals)


def to_candidate_row(unit_code, mean_mm, observed_on):
    if mean_mm is None:
        return None
    return {
        "unit_code": unit_code,
        "level_m": mean_mm,  # the water-level schema adapter maps this value
        "observed_on": observed_on,
        "source": "varsha-drishti",
    }


def extract_unit_means(path, variable, masks):
    """Reads `variable` (dims: time, lat, lon) and returns one candidate row per unit and day.

    `masks` maps unit_code to a boolean xarray.DataArray over (lat, lon). Cells that are NaN
    or outside the mask are ignored.
    """
    import xarray as xr

    rows = []
    with xr.open_dataset(path) as ds:
        field = ds[variable]
        for unit_code, mask in masks.items():
            series = field.where(mask).mean(dim=("lat", "lon"), skipna=True)
            for when, value in zip(series["time"].values, series.values):
                if value != value:  # NaN: no valid cell that day, so no reading
                    continue
                row = to_candidate_row(unit_code, float(value), str(when)[:10])
                if row is not None:
                    rows.append(row)
    return rows
