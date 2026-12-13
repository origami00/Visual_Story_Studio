use super::{checked, generator::rounded, name, types::*};
use crate::maps::geometry::{Kind, Vertex, validate};

pub(super) const VERSION: i64 = 2;
const BOUNDARY_ERROR: &str = "请选择已有的有效凸形地形区作为等高示意范围。";
const PARAMETER_ERROR: &str = "请输入范围边缘和中心的假设海拔，中心须高于边缘。";
const CLIMATE_ERROR: &str = "请同时填写合理的海平面参考温度和每千米递减率，或留空。";

fn cross(a: Vertex, b: Vertex, c: Vertex) -> f64 {
    (b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0])
}

fn convex(vertices: &[Vertex]) -> bool {
    let mut positive = false;
    let mut negative = false;
    for index in 0..vertices.len() {
        let turn = cross(
            vertices[index],
            vertices[(index + 1) % vertices.len()],
            vertices[(index + 2) % vertices.len()],
        );
        positive |= turn > 1e-12;
        negative |= turn < -1e-12;
    }
    positive ^ negative
}

fn climate(parameters: &TerrainContour) -> Result<Option<(f64, f64)>, String> {
    match (parameters.sea_level_c, parameters.lapse_c_per_km) {
        (None, None) => Ok(None),
        (Some(reference), Some(lapse))
            if (-200. ..=250.).contains(&reference) && (-30. ..=30.).contains(&lapse) =>
        {
            let valid = [parameters.edge_m, parameters.peak_m]
                .into_iter()
                .all(|height| {
                    let value = reference - (f64::from(height) / 1000.) * lapse;
                    value >= -273.15
                });
            if valid {
                Ok(Some((reference, lapse)))
            } else {
                Err(CLIMATE_ERROR.into())
            }
        }
        _ => Err(CLIMATE_ERROR.into()),
    }
}

pub(super) fn generate(
    atlas_id: &str,
    recipe: &Recipe,
    parameters: &TerrainContour,
    features: &[Feature],
) -> Result<Vec<Fields>, String> {
    checked(
        recipe.feature_type == FeatureType::Terrain
            && recipe.seed.is_empty()
            && name(&recipe.prefix)
            && recipe.prefix.chars().count() <= 160
            && (1..=6).contains(&recipe.count),
    )?;
    if !(-30_000..=50_000).contains(&parameters.edge_m)
        || !(-30_000..=50_000).contains(&parameters.peak_m)
        || parameters.edge_m >= parameters.peak_m
    {
        return Err(PARAMETER_ERROR.into());
    }
    let source = features
        .iter()
        .find(|feature| {
            feature.id == parameters.source_feature_id
                && feature.revision == parameters.source_revision
                && feature.atlas_id == atlas_id
                && !feature.archived
                && feature.fields.feature_type == FeatureType::Terrain
        })
        .ok_or(BOUNDARY_ERROR)?;
    let shape = &source.fields.vertices;
    if !validate(Kind::Area, shape) || !convex(shape) {
        return Err(BOUNDARY_ERROR.into());
    }
    let climate = climate(parameters)?;
    let summed = shape
        .iter()
        .fold([0., 0.], |a, b| [a[0] + b[0], a[1] + b[1]]);
    let center = [
        summed[0] / shape.len() as f64,
        summed[1] / shape.len() as f64,
    ];
    let mut candidates = Vec::with_capacity(recipe.count.into());
    for index in 1..=recipe.count {
        let fraction = f64::from(index) / f64::from(recipe.count + 1);
        let ratio = 1. - fraction;
        let height = f64::from(parameters.edge_m)
            + f64::from(parameters.peak_m - parameters.edge_m) * fraction;
        let vertices = shape
            .iter()
            .map(|point| {
                [
                    rounded(center[0] + (point[0] - center[0]) * ratio),
                    rounded(center[1] + (point[1] - center[1]) * ratio),
                ]
            })
            .collect::<Vec<_>>();
        if !validate(Kind::Area, &vertices) {
            return Err("地形区过小，当前图面坐标精度无法绘制这些轮廓。".into());
        }
        let mut description = format!(
            "按「{}」的图面轮廓向中心等比例收缩。假设边缘 {} 米、中心 {} 米，此轮廓的示意海拔为 {:.1} 米。",
            source.fields.name, parameters.edge_m, parameters.peak_m, height,
        );
        if let Some((reference, lapse)) = climate {
            let temperature = reference - height / 1000. * lapse;
            description.push_str(&format!(
                "采用用户设定的海平面参考温度 {:.1} °C、递减率 {:.1} °C/千米，示意温度约 {:.1} °C。地表温度、降水、风向和季节均需单独设定。",
                reference, lapse, temperature,
            ));
        }
        candidates.push(Fields {
            name: format!("{} · 等高轮廓 {}", recipe.prefix, index),
            description,
            feature_type: FeatureType::Terrain,
            vertices,
            lore_entity_id: None,
        });
    }
    Ok(candidates)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contour_rejects_concave_or_archived_source_and_impossible_temperature() {
        let mut source = Feature {
            id: "source".into(),
            atlas_id: "atlas".into(),
            revision: 3,
            archived: false,
            generation_id: None,
            fields: Fields {
                name: "地形".into(),
                description: String::new(),
                feature_type: FeatureType::Terrain,
                vertices: vec![[0., 0.], [1., 0.], [0.4, 0.4], [1., 1.], [0., 1.]],
                lore_entity_id: None,
            },
        };
        let mut parameters = TerrainContour {
            source_feature_id: source.id.clone(),
            source_revision: source.revision,
            edge_m: 0,
            peak_m: 50_000,
            sea_level_c: Some(15.),
            lapse_c_per_km: Some(30.),
        };
        let recipe = Recipe {
            seed: String::new(),
            prefix: "测试".into(),
            feature_type: FeatureType::Terrain,
            count: 1,
            contour: None,
        };
        assert!(validate(Kind::Area, &source.fields.vertices));
        assert_eq!(
            generate("atlas", &recipe, &parameters, std::slice::from_ref(&source)).unwrap_err(),
            BOUNDARY_ERROR
        );
        source.fields.vertices = vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]];
        assert_eq!(
            generate("atlas", &recipe, &parameters, std::slice::from_ref(&source)).unwrap_err(),
            CLIMATE_ERROR
        );
        parameters.sea_level_c = None;
        parameters.lapse_c_per_km = None;
        assert_eq!(
            generate(
                "other-atlas",
                &recipe,
                &parameters,
                std::slice::from_ref(&source)
            )
            .unwrap_err(),
            BOUNDARY_ERROR
        );
        source.archived = true;
        assert_eq!(
            generate("atlas", &recipe, &parameters, &[source]).unwrap_err(),
            BOUNDARY_ERROR
        );
    }
}
