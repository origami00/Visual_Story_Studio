use serde::{Deserialize, Serialize};

const EPSILON: f64 = 1e-9;
pub(crate) type Vertex = [f64; 2];

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Kind {
    Point,
    Line,
    Area,
}

impl Kind {
    pub fn sql(self) -> &'static str {
        match self {
            Self::Point => "point",
            Self::Line => "line",
            Self::Area => "area",
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub(super) enum Calibration {
    Keep,
    Anchors { old: [Vertex; 3], new: [Vertex; 3] },
}

fn valid(v: Vertex) -> bool {
    v.into_iter()
        .all(|coordinate| (0.0..=1.0).contains(&coordinate))
}

fn sub(a: Vertex, b: Vertex) -> Vertex {
    [a[0] - b[0], a[1] - b[1]]
}
fn cross(a: Vertex, b: Vertex) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

fn between(p: Vertex, a: Vertex, b: Vertex) -> bool {
    (0..2).all(|axis| {
        p[axis] >= a[axis].min(b[axis]) - EPSILON && p[axis] <= a[axis].max(b[axis]) + EPSILON
    })
}

fn intersects(a: Vertex, b: Vertex, c: Vertex, d: Vertex) -> bool {
    let p = cross(sub(b, a), sub(c, a));
    let q = cross(sub(b, a), sub(d, a));
    let r = cross(sub(d, c), sub(a, c));
    let s = cross(sub(d, c), sub(b, c));
    (p * q < 0.0 && r * s < 0.0)
        || (p.abs() < EPSILON && between(c, a, b))
        || (q.abs() < EPSILON && between(d, a, b))
        || (r.abs() < EPSILON && between(a, c, d))
        || (s.abs() < EPSILON && between(b, c, d))
}

pub(crate) fn validate(kind: Kind, vertices: &[Vertex]) -> bool {
    let n = vertices.len();
    if n > 512
        || vertices.iter().any(|v| !valid(*v))
        || vertices.windows(2).any(|pair| pair[0] == pair[1])
    {
        return false;
    }
    match kind {
        Kind::Point => n == 1,
        Kind::Line => n >= 2,
        Kind::Area => {
            if n < 3 || vertices[0] == vertices[n - 1] {
                return false;
            }
            let loop_area: f64 = (0..n)
                .map(|i| cross(vertices[i], vertices[(i + 1) % n]))
                .sum();
            loop_area.abs() > EPSILON
                && (0..n).all(|i| {
                    let next = (i + 1) % n;
                    (i + 1..n).all(|j| {
                        let after = (j + 1) % n;
                        next == j
                            || after == i
                            || !intersects(
                                vertices[i],
                                vertices[next],
                                vertices[j],
                                vertices[after],
                            )
                    })
                })
        }
    }
}

pub(super) struct Transform {
    before: Vertex,
    after: Vertex,
    axes: [Vertex; 2],
}

impl Transform {
    pub fn new(calibration: &Calibration) -> Result<Self, String> {
        match calibration {
            Calibration::Keep => Ok(Self {
                before: [0.0, 0.0],
                after: [0.0, 0.0],
                axes: [[1.0, 0.0], [0.0, 1.0]],
            }),
            Calibration::Anchors { old, new } => {
                if !old.iter().chain(new).all(|point| valid(*point)) {
                    return Err("校准锚点必须在图片范围内。".into());
                }
                let x = sub(old[1], old[0]);
                let y = sub(old[2], old[0]);
                let u = sub(new[1], new[0]);
                let v = sub(new[2], new[0]);
                let from = cross(x, y);
                let to = cross(u, v);
                if from.abs() < EPSILON || to.abs() < EPSILON || from.signum() != to.signum() {
                    return Err("请使用不同位置且方向一致的三个不共线锚点。".into());
                }
                Ok(Self {
                    before: old[0],
                    after: new[0],
                    axes: [
                        [
                            (u[0] * y[1] - v[0] * x[1]) / from,
                            (u[1] * y[1] - v[1] * x[1]) / from,
                        ],
                        [
                            (v[0] * x[0] - u[0] * y[0]) / from,
                            (v[1] * x[0] - u[1] * y[0]) / from,
                        ],
                    ],
                })
            }
        }
    }

    pub fn vertex(&self, vertex: Vertex) -> Result<Vertex, String> {
        let [x, y] = sub(vertex, self.before);
        let result = [
            self.after[0] + x * self.axes[0][0] + y * self.axes[1][0],
            self.after[1] + x * self.axes[0][1] + y * self.axes[1][1],
        ];
        if result
            .into_iter()
            .any(|coordinate| !(-EPSILON..=1.0 + EPSILON).contains(&coordinate))
        {
            return Err("校准后有标注落在新图片范围以外，请调整锚点。".into());
        }
        Ok(result.map(|coordinate| coordinate.clamp(0.0, 1.0)))
    }
}
