use super::{INVALID, checked, contour, name, types::*};
use crate::maps::geometry::{Kind, Vertex, validate};
use sha2::{Digest, Sha256};

const VERSION: i64 = 1;

pub(super) fn rounded(value: f64) -> f64 {
    (value * 1_000_000.).round() / 1_000_000.
}

struct Random(u64);
impl Random {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        let word = self.0.wrapping_mul(0x2545_f491_4f6c_dd1d);
        ((word >> 40) as f64) / 16_777_216.
    }
}

fn seeded(recipe: &Recipe) -> Result<Vec<Fields>, String> {
    checked(
        name(&recipe.prefix)
            && recipe.prefix.chars().count() <= 160
            && !recipe.seed.is_empty()
            && recipe.seed.len() <= 128
            && !recipe.seed.chars().any(char::is_control)
            && (1..=9).contains(&recipe.count),
    )?;
    let bytes = serde_json::to_vec(&(VERSION, recipe)).map_err(|_| INVALID)?;
    let digest = Sha256::digest(&bytes);
    let mut random =
        Random(u64::from_le_bytes(digest[..8].try_into().expect("SHA-256 prefix")).max(1));
    let side = (f64::from(recipe.count).sqrt().ceil()) as u8;
    let cell = 0.84 / f64::from(side);
    let mut candidates = Vec::with_capacity(recipe.count.into());
    // A fixed radial template avoids crossing boundaries and provides a portable seeded preview.
    const AXES: [Vertex; 8] = [
        [1., 0.],
        [0.72, 0.72],
        [0., 1.],
        [-0.72, 0.72],
        [-1., 0.],
        [-0.72, -0.72],
        [0., -1.],
        [0.72, -0.72],
    ];
    for index in 0..recipe.count {
        let center = [
            0.08 + cell * (f64::from(index % side) + 0.5),
            0.08 + cell * (f64::from(index / side) + 0.5),
        ];
        let vertices = if recipe.feature_type.kind() == Kind::Area {
            AXES.iter()
                .map(|axis| {
                    let radius = cell * (0.21 + random.next() * 0.16);
                    [
                        rounded(center[0] + axis[0] * radius),
                        rounded(center[1] + axis[1] * radius),
                    ]
                })
                .collect::<Vec<_>>()
        } else {
            (0..5)
                .map(|i| {
                    [
                        rounded(center[0] + cell * (0.17 * f64::from(i) - 0.34)),
                        rounded(center[1] + cell * (random.next() - 0.5) * 0.43),
                    ]
                })
                .collect()
        };
        checked(validate(recipe.feature_type.kind(), &vertices))?;
        candidates.push(Fields {
            name: format!(
                "{} · {} {}",
                recipe.prefix,
                recipe.feature_type.name(),
                index + 1
            ),
            description: String::new(),
            feature_type: recipe.feature_type,
            vertices,
            lore_entity_id: None,
        });
    }
    Ok(candidates)
}

pub(super) fn version(recipe: &Recipe) -> i64 {
    if recipe.contour.is_some() {
        contour::VERSION
    } else {
        VERSION
    }
}

pub(super) fn generate(
    atlas: &str,
    snapshot: &str,
    recipe: &Recipe,
    features: &[Feature],
) -> Result<Generation, String> {
    let candidates = match &recipe.contour {
        Some(parameters) => contour::generate(atlas, recipe, parameters, features)?,
        None => seeded(recipe)?,
    };
    let sealed = serde_json::to_vec(&(atlas, snapshot, version(recipe), recipe, &candidates))
        .map_err(|_| INVALID)?;
    Ok(Generation {
        token: format!("{:x}", Sha256::digest(sealed)),
        candidates,
    })
}
