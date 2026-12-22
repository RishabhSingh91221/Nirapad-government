//! Boundary geometry: validity, point-in-polygon and overlap screening (architecture section 7,
//! gap G32).
//!
//! Scope and limits, stated here so no caller mistakes them:
//! - Coordinates are treated as planar (x = longitude, y = latitude, or projected metres). This
//!   is a screening check for district-scale boundaries, not a geodesic computation. Callers
//!   that need area in square metres must project first.
//! - Polygons are simple rings: no holes, one outer ring. A ring with a self-intersection is
//!   refused by `validate_ring`.
//! - Points on an edge or vertex count as inside for `point_in_polygon`.
//! - `polygons_overlap` reports interiors that share area. Polygons that touch only along an
//!   edge or at a vertex do not overlap.
//!
//! Every function is pure and returns the same answer for the same input.

use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Error, PartialEq)]
pub enum GeometryError {
    #[error("a ring needs at least three distinct vertices")]
    TooFewVertices,
    #[error("a coordinate is not a finite number")]
    NonFinite,
    #[error("the ring has zero area")]
    ZeroArea,
    #[error("the ring crosses itself between edges {0} and {1}")]
    SelfIntersection(usize, usize),
}

/// Tolerance for coordinate comparisons. Coordinates are expected to be degrees or metres, so
/// a tolerance of a billionth of a unit is far below any meaningful boundary difference.
const EPS: f64 = 1e-9;

fn cross(o: Point, a: Point, b: Point) -> f64 {
    (a.x - o.x) * (b.y - o.y) - (a.y - o.y) * (b.x - o.x)
}

fn on_segment(p: Point, a: Point, b: Point) -> bool {
    cross(a, b, p).abs() <= EPS
        && p.x >= a.x.min(b.x) - EPS
        && p.x <= a.x.max(b.x) + EPS
        && p.y >= a.y.min(b.y) - EPS
        && p.y <= a.y.max(b.y) + EPS
}

/// Signed shoelace area. Positive for counter-clockwise rings.
pub fn signed_area(ring: &[Point]) -> f64 {
    let n = ring.len();
    let mut sum = 0.0;
    for i in 0..n {
        let a = ring[i];
        let b = ring[(i + 1) % n];
        sum += a.x * b.y - b.x * a.y;
    }
    sum / 2.0
}

/// Checks that a ring is a usable simple polygon. A closing vertex equal to the first is
/// allowed and ignored.
pub fn validate_ring(ring: &[Point]) -> Result<(), GeometryError> {
    if ring.iter().any(|p| !p.x.is_finite() || !p.y.is_finite()) {
        return Err(GeometryError::NonFinite);
    }
    let mut pts: Vec<Point> = ring.to_vec();
    if pts.len() >= 2 && same(pts[0], pts[pts.len() - 1]) {
        pts.pop();
    }
    let distinct = pts
        .iter()
        .enumerate()
        .all(|(i, p)| pts.iter().skip(i + 1).all(|q| !same(*p, *q)));
    if pts.len() < 3 || !distinct {
        return Err(GeometryError::TooFewVertices);
    }
    // Self-intersection is checked before area: a bowtie has zero net area, and it must be
    // reported as a crossing, not as a flat ring.
    let n = pts.len();
    for i in 0..n {
        let a = pts[i];
        let b = pts[(i + 1) % n];
        for j in (i + 1)..n {
            // Edges that share a vertex with edge i are adjacent and may touch there.
            if j == i || (j + 1) % n == i || (i + 1) % n == j {
                continue;
            }
            let c = pts[j];
            let d = pts[(j + 1) % n];
            if segments_touch(a, b, c, d) {
                return Err(GeometryError::SelfIntersection(i, j));
            }
        }
    }
    if signed_area(&pts).abs() <= EPS {
        return Err(GeometryError::ZeroArea);
    }
    Ok(())
}

fn same(a: Point, b: Point) -> bool {
    (a.x - b.x).abs() <= EPS && (a.y - b.y).abs() <= EPS
}

/// True when the closed segments ab and cd share at least one point.
fn segments_touch(a: Point, b: Point, c: Point, d: Point) -> bool {
    let d1 = cross(c, d, a);
    let d2 = cross(c, d, b);
    let d3 = cross(a, b, c);
    let d4 = cross(a, b, d);
    if ((d1 > EPS && d2 < -EPS) || (d1 < -EPS && d2 > EPS))
        && ((d3 > EPS && d4 < -EPS) || (d3 < -EPS && d4 > EPS))
    {
        return true;
    }
    on_segment(a, c, d) || on_segment(b, c, d) || on_segment(c, a, b) || on_segment(d, a, b)
}

/// Ray-casting test. Points on the boundary are inside.
pub fn point_in_polygon(p: Point, ring: &[Point]) -> bool {
    let n = ring.len();
    if n < 3 {
        return false;
    }
    let mut inside = false;
    let mut j = n - 1;
    for i in 0..n {
        let a = ring[i];
        let b = ring[j];
        if on_segment(p, a, b) {
            return true;
        }
        if (a.y > p.y) != (b.y > p.y) {
            let x_cross = (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x;
            if p.x < x_cross {
                inside = !inside;
            }
        }
        j = i;
    }
    inside
}

/// True when a point is inside the polygon and not on its boundary.
fn strictly_inside(p: Point, ring: &[Point]) -> bool {
    point_in_polygon(p, ring)
        && !ring.iter().enumerate().any(|(i, a)| {
            let b = ring[(i + 1) % ring.len()];
            on_segment(p, *a, b)
        })
}

/// True when the two simple polygons share interior area.
pub fn polygons_overlap(a: &[Point], b: &[Point]) -> bool {
    let (na, nb) = (a.len(), b.len());
    // A proper crossing of edges means the interiors meet.
    for i in 0..na {
        for j in 0..nb {
            let (p, q) = (a[i], a[(i + 1) % na]);
            let (r, s) = (b[j], b[(j + 1) % nb]);
            let d1 = cross(r, s, p);
            let d2 = cross(r, s, q);
            let d3 = cross(p, q, r);
            let d4 = cross(p, q, s);
            if ((d1 > EPS && d2 < -EPS) || (d1 < -EPS && d2 > EPS))
                && ((d3 > EPS && d4 < -EPS) || (d3 < -EPS && d4 > EPS))
            {
                return true;
            }
        }
    }
    // No crossings: either disjoint, nested, or equal. A vertex strictly inside the other polygon
    // settles nesting. Equal rings have every vertex on the other boundary, so their centroid
    // decides.
    if a.iter().any(|p| strictly_inside(*p, b)) || b.iter().any(|p| strictly_inside(*p, a)) {
        return true;
    }
    if na >= 3 && nb >= 3 && same_ring(a, b) {
        return true;
    }
    // A polygon whose vertices all lie on the other's boundary (a triangle in a square's corner,
    // say) is caught by probing just inside each edge. A probe is accepted only when it is
    // strictly inside both polygons, so this check cannot report a false overlap.
    interior_probe_inside(a, b) || interior_probe_inside(b, a)
}

/// Probes a point just inside each edge of `ring` and tests it against both polygons.
fn interior_probe_inside(ring: &[Point], other: &[Point]) -> bool {
    let n = ring.len();
    let sign = if signed_area(ring) >= 0.0 { 1.0 } else { -1.0 };
    for i in 0..n {
        let a = ring[i];
        let b = ring[(i + 1) % n];
        let (dx, dy) = (b.x - a.x, b.y - a.y);
        let len = (dx * dx + dy * dy).sqrt();
        if len <= EPS {
            continue;
        }
        // Left normal of a counter-clockwise edge points into the interior; `sign` flips it for
        // clockwise rings.
        let (nx, ny) = (-dy / len * sign, dx / len * sign);
        let delta = len * 1e-6;
        let probe = Point {
            x: (a.x + b.x) / 2.0 + nx * delta,
            y: (a.y + b.y) / 2.0 + ny * delta,
        };
        if strictly_inside(probe, ring) && strictly_inside(probe, other) {
            return true;
        }
    }
    false
}

fn same_ring(a: &[Point], b: &[Point]) -> bool {
    a.len() == b.len() && a.iter().all(|p| b.iter().any(|q| same(*p, *q)))
}

/// Returns the pairs of ids whose polygons overlap. Pairs come back as (lower, higher) in
/// sorted order, so the output is stable.
pub fn overlapping_pairs<I: Clone + Ord>(polys: &[(I, Vec<Point>)]) -> Vec<(I, I)> {
    let mut out = Vec::new();
    for (i, (ida, ra)) in polys.iter().enumerate() {
        for (idb, rb) in polys.iter().skip(i + 1) {
            if polygons_overlap(ra, rb) {
                let (lo, hi) = if ida <= idb {
                    (ida.clone(), idb.clone())
                } else {
                    (idb.clone(), ida.clone())
                };
                out.push((lo, hi));
            }
        }
    }
    out.sort();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(x: f64, y: f64) -> Point {
        Point { x, y }
    }

    fn square(x0: f64, y0: f64, s: f64) -> Vec<Point> {
        vec![p(x0, y0), p(x0 + s, y0), p(x0 + s, y0 + s), p(x0, y0 + s)]
    }

    #[test]
    fn valid_square_accepted_and_closing_vertex_ignored() {
        let mut ring = square(0.0, 0.0, 2.0);
        assert_eq!(validate_ring(&ring), Ok(()));
        ring.push(p(0.0, 0.0));
        assert_eq!(validate_ring(&ring), Ok(()));
    }

    #[test]
    fn too_few_or_duplicate_vertices_refused() {
        assert_eq!(
            validate_ring(&[p(0.0, 0.0), p(1.0, 0.0)]),
            Err(GeometryError::TooFewVertices)
        );
        assert_eq!(
            validate_ring(&[p(0.0, 0.0), p(0.0, 0.0), p(1.0, 1.0)]),
            Err(GeometryError::TooFewVertices)
        );
    }

    #[test]
    fn collinear_ring_has_zero_area() {
        assert_eq!(
            validate_ring(&[p(0.0, 0.0), p(1.0, 1.0), p(2.0, 2.0)]),
            Err(GeometryError::ZeroArea)
        );
    }

    #[test]
    fn bowtie_is_self_intersecting() {
        let bow = vec![p(0.0, 0.0), p(2.0, 2.0), p(2.0, 0.0), p(0.0, 2.0)];
        assert!(matches!(
            validate_ring(&bow),
            Err(GeometryError::SelfIntersection(_, _))
        ));
    }

    #[test]
    fn non_finite_coordinate_refused() {
        assert_eq!(
            validate_ring(&[p(0.0, 0.0), p(f64::NAN, 1.0), p(1.0, 1.0)]),
            Err(GeometryError::NonFinite)
        );
    }

    #[test]
    fn area_sign_and_size() {
        let sq = square(0.0, 0.0, 3.0);
        assert!((signed_area(&sq) - 9.0).abs() < 1e-12);
        let mut cw = sq.clone();
        cw.reverse();
        assert!((signed_area(&cw) + 9.0).abs() < 1e-12);
    }

    #[test]
    fn point_inside_outside_and_on_boundary() {
        let sq = square(0.0, 0.0, 2.0);
        assert!(point_in_polygon(p(1.0, 1.0), &sq));
        assert!(!point_in_polygon(p(3.0, 1.0), &sq));
        assert!(point_in_polygon(p(2.0, 1.0), &sq), "edge counts as inside");
        assert!(
            point_in_polygon(p(0.0, 0.0), &sq),
            "vertex counts as inside"
        );
    }

    #[test]
    fn concave_polygon_point_test() {
        // An L shape: the notch at the top right is outside.
        let l = vec![
            p(0.0, 0.0),
            p(4.0, 0.0),
            p(4.0, 1.0),
            p(1.0, 1.0),
            p(1.0, 4.0),
            p(0.0, 4.0),
        ];
        assert!(point_in_polygon(p(0.5, 3.0), &l));
        assert!(!point_in_polygon(p(3.0, 3.0), &l));
    }

    #[test]
    fn shared_edge_is_not_overlap() {
        let a = square(0.0, 0.0, 2.0);
        let b = square(2.0, 0.0, 2.0);
        assert!(!polygons_overlap(&a, &b));
    }

    #[test]
    fn partial_overlap_detected_by_crossing() {
        let a = square(0.0, 0.0, 2.0);
        let b = square(1.0, 1.0, 2.0);
        assert!(polygons_overlap(&a, &b));
    }

    #[test]
    fn nested_polygon_overlaps() {
        let outer = square(0.0, 0.0, 10.0);
        let inner = square(2.0, 2.0, 1.0);
        assert!(polygons_overlap(&outer, &inner));
        assert!(polygons_overlap(&inner, &outer));
    }

    #[test]
    fn identical_polygons_overlap() {
        let a = square(0.0, 0.0, 2.0);
        assert!(polygons_overlap(&a, &a.clone()));
    }

    #[test]
    fn triangle_inside_square_with_vertices_on_boundary_overlaps() {
        let sq = square(0.0, 0.0, 4.0);
        let tri = vec![p(0.0, 0.0), p(4.0, 0.0), p(0.0, 4.0)];
        assert!(polygons_overlap(&sq, &tri));
        assert!(polygons_overlap(&tri, &sq));
    }

    #[test]
    fn clockwise_ring_overlap_matches_counter_clockwise() {
        let mut a = square(0.0, 0.0, 2.0);
        a.reverse();
        let b = square(1.0, 1.0, 2.0);
        assert!(polygons_overlap(&a, &b));
    }

    #[test]
    fn disjoint_polygons_do_not_overlap() {
        assert!(!polygons_overlap(
            &square(0.0, 0.0, 1.0),
            &square(5.0, 5.0, 1.0)
        ));
    }

    #[test]
    fn overlapping_pairs_are_sorted_and_stable() {
        let polys = vec![
            ("b", square(0.0, 0.0, 2.0)),
            ("a", square(1.0, 1.0, 2.0)),
            ("c", square(10.0, 10.0, 1.0)),
        ];
        assert_eq!(overlapping_pairs(&polys), vec![("a", "b")]);
    }
}
