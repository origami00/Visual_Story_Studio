use super::*;

const HOME: Area = Area {
    origin: [0, 48],
    size: [1920, 1032],
    scale: 1.0,
};
const LEFT: Area = Area {
    origin: [-2560, -180],
    size: [2560, 1388],
    scale: 1.5,
};
const TOP: Area = Area {
    origin: [56, -2160],
    size: [3784, 2160],
    scale: 2.0,
};
const FRAME: Frame = Frame {
    position: [0, 0],
    outer: [776, 679],
    client: [760, 640],
};
fn projected(plan: Plan, frame: Frame) -> Frame {
    Frame {
        position: plan.position,
        client: plan.client,
        outer: std::array::from_fn(|i| plan.client[i] + (frame.outer[i] - frame.client[i])),
    }
}
#[test]
fn scaled_monitor_migration_uses_new_decoration_and_preserves_logical_client() {
    let logical = FRAME.logical(1.0).unwrap();
    let first = LEFT.fit(FRAME, logical, 0, Some([10_000, 10_000])).unwrap();
    assert_eq!(first.client, [1140, 960]);
    let moved = Frame {
        position: first.position,
        client: first.client,
        outer: [1164, 1019],
    };
    assert!(!LEFT.contains(moved));
    let next = LEFT.fit(moved, logical, 0, Some([10_000, 10_000])).unwrap();
    let settled = projected(next, moved);
    assert!(LEFT.contains(settled));
    assert_eq!(settled.position, [-1164, 189]);
    assert_eq!(LEFT.relative(settled), Some([10_000, 10_000]));
    assert_eq!(settled.logical(LEFT.scale), Some([760, 640]));
}

#[test]
fn detached_order_and_recovery_order_survive_unplug_or_stale_monitor() {
    let attached = [TOP, HOME, LEFT, HOME];
    assert_eq!(
        candidates(&attached, Some(HOME), true, 0),
        [TOP, LEFT, HOME]
    );
    assert_eq!(
        candidates(&attached, Some(HOME), true, 1),
        [LEFT, TOP, HOME]
    );
    assert_eq!(
        candidates(&attached, Some(HOME), false, 0),
        [HOME, TOP, LEFT]
    );
    assert_eq!(candidates(&[HOME], Some(LEFT), true, 2), [HOME]);
    assert_eq!(candidates(&[HOME], None, true, 2), [HOME]);
    assert!(candidates(&[], Some(HOME), false, 1).is_empty());
}

#[test]
fn every_fit_has_a_visible_full_frame_even_at_negative_origins_and_large_extent() {
    for area in [
        HOME,
        LEFT,
        TOP,
        Area {
            origin: [i32::MIN, i32::MIN],
            size: [u32::MAX, u32::MAX],
            scale: 1.25,
        },
    ] {
        for size in [[760, 640], [3840, 2160], [1, 1]] {
            for anchor in [0, 1, 2307, 5000, 9999, 10000] {
                let plan = area
                    .fit(FRAME, size, 1, Some([anchor, 10_000 - anchor]))
                    .unwrap();
                let actual = projected(plan, FRAME);
                assert!(area.contains(actual));
                let relative = area.relative(actual).unwrap();
                assert!(relative.into_iter().all(|p| p <= PLACEMENT_SCALE));
            }
        }
    }
}

#[test]
fn tiny_areas_never_lose_the_title_bar_or_force_an_inaccessible_window() {
    let exact = Area {
        size: [436, 359],
        ..HOME
    };
    let planned = exact.fit(FRAME, [760, 640], 2, None).unwrap();
    assert_eq!(planned.client, [420, 320]);
    assert_eq!(planned.position, exact.origin);
    let positioned = projected(planned, FRAME);
    assert_eq!(exact.relative(positioned), Some([0, 0]));
    assert!(exact.contains(positioned));
    for size in [[435, 359], [436, 358], [10, 10], [0, 0]] {
        assert_eq!(Area { size, ..HOME }.fit(FRAME, [760, 640], 0, None), None);
    }
    assert!(!HOME.contains(Frame {
        position: [0, 47],
        ..FRAME
    }));
    assert!(!HOME.contains(Frame {
        position: [1145, 48],
        ..FRAME
    }));
}

#[test]
fn invalid_driver_metrics_and_positions_are_not_treated_as_success() {
    for scale in [0.0, -1.0, f64::INFINITY, f64::NAN] {
        let area = Area { scale, ..HOME };
        assert!(candidates(&[area], None, false, 0).is_empty());
        assert_eq!(FRAME.logical(scale), None);
        assert!(area.fit(FRAME, FRAME.client, 0, None).is_none());
    }
    let huge = Area {
        origin: [i32::MAX - 100, 0],
        ..HOME
    };
    assert!(huge.fit(FRAME, FRAME.client, 0, None).is_none());
    let inconsistent = Frame {
        client: [800, 0],
        ..FRAME
    };
    assert_eq!(HOME.relative(inconsistent), None);
    assert!(HOME.fit(inconsistent, FRAME.client, 0, None).is_none());
    assert!(HOME.fit(FRAME, FRAME.client, 0, Some([10001, 0])).is_none());
    let plan = HOME.fit(FRAME, FRAME.client, usize::MAX, None).unwrap();
    assert!(HOME.contains(projected(plan, FRAME)));
}
