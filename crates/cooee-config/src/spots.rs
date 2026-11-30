//! Popup spots — the faces window's Talk and Aside, the controls window's dock beside it, and
//! where the share window was last left — and sizes: pure geometry in logical points, top-left
//! origin (Tauri's screen coordinate space).

use serde::{Deserialize, Serialize};

use crate::Size;

/// The gap between a popup and the screen edge it is placed against.
pub const EDGE_INSET: f64 = 24.0;
const SPOTS_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    fn overlap(&self, o: &Rect) -> f64 {
        let w = (self.x + self.w).min(o.x + o.w) - self.x.max(o.x);
        let h = (self.y + self.h).min(o.y + o.h) - self.y.max(o.y);
        if w > 0.0 && h > 0.0 {
            w * h
        } else {
            0.0
        }
    }
}

/// The saved spots. `None` means "never saved": the default for that spot applies.
#[derive(Debug, Default, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Spots {
    pub talk: Option<Rect>,
    pub aside: Option<Rect>,
    /// Where the share window was last left — written whenever it moves or resizes.
    #[serde(default)]
    pub share: Option<Rect>,
    /// The controls window's size (w, h) as you last left it; where it goes is the dock's.
    #[serde(default)]
    pub controls_size: Option<(f64, f64)>,
}

/// The controls window's first size: a 16:9 preview beside three buttons.
pub const CONTROLS_SIZE: (f64, f64) = (440.0, 220.0);
/// The share window's first size; after that, whatever you made it.
const SHARE_SIZE: (f64, f64) = (960.0, 600.0);

/// The controls window docked flush against the faces window: to its right with tops aligned,
/// or to its left when the faces window's screen has no room on the right (Aside, in the
/// bottom-right corner).
pub fn dock_controls(faces: Rect, (w, h): (f64, f64), screens: &[Rect]) -> Rect {
    let right = faces.x + faces.w;
    let fits_right = screen_of(faces, screens).is_none_or(|s| right + w <= s.x + s.w);
    let r = Rect {
        x: if fits_right { right } else { faces.x - w },
        y: faces.y,
        w,
        h,
    };
    clamp_to_screens(r, screens)
}

/// The controls window before the faces window exists: the bottom-left corner of `screen`.
pub fn default_controls(screen: Rect, (w, h): (f64, f64)) -> Rect {
    Rect {
        x: screen.x + EDGE_INSET,
        y: screen.y + screen.h - h - EDGE_INSET,
        w,
        h,
    }
}

/// Whether a popup's `current` rect is a move or resize by hand, not the echo of cooee placing
/// it at `placed` (the Moved/Resized events `set_position`/`set_size` fire, which round through
/// physical pixels). Placement may have clamped a saved spot onto a smaller screen set; writing
/// that back would lose the spot the user chose.
pub fn moved_by_hand(current: Rect, placed: Option<Rect>) -> bool {
    let Some(p) = placed else {
        return true;
    };
    let near = |a: f64, b: f64| (a - b).abs() < 1.0;
    !(near(current.x, p.x) && near(current.y, p.y) && near(current.w, p.w) && near(current.h, p.h))
}

/// The share window's default: centred on `screen`.
pub fn default_share(screen: Rect) -> Rect {
    let (w, h) = SHARE_SIZE;
    Rect {
        x: screen.x + (screen.w - w) / 2.0,
        y: screen.y + (screen.h - h) / 2.0,
        w,
        h,
    }
}

/// The share window's size buttons, each a share of its screen's work area in both directions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShareSize {
    Small,
    Medium,
    Large,
    Fill,
}

impl ShareSize {
    pub fn named(name: &str) -> Option<ShareSize> {
        Some(match name {
            "small" => ShareSize::Small,
            "medium" => ShareSize::Medium,
            "large" => ShareSize::Large,
            "fill" => ShareSize::Fill,
            _ => return None,
        })
    }

    fn fraction(self) -> f64 {
        match self {
            ShareSize::Small => 1.0 / 3.0,
            ShareSize::Medium => 0.5,
            ShareSize::Large => 0.75,
            ShareSize::Fill => 1.0,
        }
    }
}

/// The share window at `size` on the screen it is on, keeping its centre where it can.
pub fn share_sized(current: Rect, size: ShareSize, screens: &[Rect]) -> Rect {
    let Some(s) = screen_of(current, screens) else {
        return current;
    };
    let (w, h) = (s.w * size.fraction(), s.h * size.fraction());
    let r = Rect {
        x: current.x + current.w / 2.0 - w / 2.0,
        y: current.y + current.h / 2.0 - h / 2.0,
        w,
        h,
    };
    clamp_to_screens(r, &[s])
}

/// The minimised share window: a thumbnail of the share with its toolbar.
pub const SHARE_TILE: (f64, f64) = (320.0, 208.0);

/// The minimised share window, tucked into the bottom-right corner of the screen it is on.
pub fn share_tile(current: Rect, screens: &[Rect]) -> Rect {
    let Some(s) = screen_of(current, screens) else {
        return current;
    };
    let (w, h) = SHARE_TILE;
    Rect {
        x: s.x + s.w - w - EDGE_INSET,
        y: s.y + s.h - h - EDGE_INSET,
        w,
        h,
    }
}

#[derive(Serialize, Deserialize)]
struct SpotsFile {
    version: u32,
    #[serde(flatten)]
    spots: Spots,
}

impl Spots {
    pub fn to_json(&self) -> String {
        serde_json::to_string(&SpotsFile {
            version: SPOTS_VERSION,
            spots: *self,
        })
        .expect("spots serialize")
    }

    /// An unreadable file, or one from another version, is no saved spots.
    pub fn from_json(s: &str) -> Spots {
        match serde_json::from_str::<SpotsFile>(s) {
            Ok(f) if f.version == SPOTS_VERSION => f.spots,
            _ => Spots::default(),
        }
    }
}

/// Talk, the faces window's primary spot: centred on `screen` and flush with its top (`screen`
/// is the work area, so directly under the menu bar) — directly under the webcam of a laptop or
/// a TV-mounted camera, so you look at the camera while watching faces.
pub fn default_talk(screen: Rect, size: Size) -> Rect {
    let (w, h) = (size.width as f64, size.height as f64);
    Rect {
        x: screen.x + (screen.w - w) / 2.0,
        y: screen.y,
        w,
        h,
    }
}

/// Aside's default: the bottom-right corner of `screen`.
pub fn default_aside(screen: Rect, size: Size) -> Rect {
    let (w, h) = (size.width as f64, size.height as f64);
    Rect {
        x: screen.x + screen.w - w - EDGE_INSET,
        y: screen.y + screen.h - h - EDGE_INSET,
        w,
        h,
    }
}

/// The next size wider than `current`, wrapping to the smallest, by [`resized`].
pub fn cycle_size(current: Rect, sizes: &[Size]) -> Rect {
    let next = sizes
        .iter()
        .find(|s| s.width as f64 > current.w)
        .or_else(|| sizes.first())
        .copied()
        .unwrap_or(Size {
            width: current.w as u32,
            height: current.h as u32,
        });
    resized(current, next)
}

/// `current` at `size`; the top-centre stays put.
pub fn resized(current: Rect, size: Size) -> Rect {
    let (w, h) = (size.width as f64, size.height as f64);
    Rect {
        x: current.x + current.w / 2.0 - w / 2.0,
        y: current.y,
        w,
        h,
    }
}

/// The screen `r` overlaps most, else the first.
fn screen_of(r: Rect, screens: &[Rect]) -> Option<Rect> {
    let first = *screens.first()?;
    Some(
        screens
            .iter()
            .fold((first, r.overlap(&first)), |best, s| {
                let o = r.overlap(s);
                if o > best.1 {
                    (*s, o)
                } else {
                    best
                }
            })
            .0,
    )
}

/// Fit `r` wholly onto the screen it overlaps most (the first screen if it overlaps none),
/// shrinking it if it is bigger than that screen.
pub fn clamp_to_screens(r: Rect, screens: &[Rect]) -> Rect {
    let Some(s) = screen_of(r, screens) else {
        return r;
    };
    let w = r.w.min(s.w);
    let h = r.h.min(s.h);
    Rect {
        x: r.x.clamp(s.x, s.x + s.w - w),
        y: r.y.clamp(s.y, s.y + s.h - h),
        w,
        h,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Size;

    const TV: Rect = Rect {
        x: 0.0,
        y: 0.0,
        w: 3840.0,
        h: 2160.0,
    };
    const SIZES: [Size; 3] = [
        Size {
            width: 360,
            height: 225,
        },
        Size {
            width: 560,
            height: 350,
        },
        Size {
            width: 800,
            height: 500,
        },
    ];

    #[test]
    fn default_talk_is_top_centre_flush_under_the_menu_bar() {
        let work_area = Rect { y: 25.0, ..TV };
        let r = default_talk(
            work_area,
            Size {
                width: 560,
                height: 350,
            },
        );
        assert_eq!(
            r,
            Rect {
                x: 1640.0,
                y: 25.0,
                w: 560.0,
                h: 350.0
            }
        );
    }

    #[test]
    fn default_aside_is_bottom_right_inset() {
        let r = default_aside(
            TV,
            Size {
                width: 360,
                height: 225,
            },
        );
        assert_eq!(
            r,
            Rect {
                x: 3840.0 - 360.0 - 24.0,
                y: 2160.0 - 225.0 - 24.0,
                w: 360.0,
                h: 225.0
            }
        );
    }

    #[test]
    fn cycle_size_steps_and_wraps_keeping_top_centre() {
        let small = Rect {
            x: 1740.0,
            y: 24.0,
            w: 360.0,
            h: 225.0,
        };
        let mid = cycle_size(small, &SIZES);
        assert_eq!(
            mid,
            Rect {
                x: 1640.0,
                y: 24.0,
                w: 560.0,
                h: 350.0
            }
        );
        let big = cycle_size(mid, &SIZES);
        assert_eq!(big.w, 800.0);
        assert_eq!(big.x + big.w / 2.0, 1920.0);
        let wrapped = cycle_size(big, &SIZES);
        assert_eq!(wrapped.w, 360.0);
        assert_eq!(wrapped.y, 24.0);
    }

    #[test]
    fn cycle_size_from_a_hand_resized_width_goes_to_the_next_larger() {
        let odd = Rect {
            x: 0.0,
            y: 0.0,
            w: 400.0,
            h: 300.0,
        };
        assert_eq!(cycle_size(odd, &SIZES).w, 560.0);
    }

    #[test]
    fn clamp_moves_offscreen_rect_onto_screen() {
        let laptop = Rect {
            x: -1512.0,
            y: 0.0,
            w: 1512.0,
            h: 982.0,
        };
        // Saved on a screen that has since been unplugged: overlaps nothing.
        let gone = Rect {
            x: 5000.0,
            y: 100.0,
            w: 560.0,
            h: 350.0,
        };
        let r = clamp_to_screens(gone, &[TV, laptop]);
        assert_eq!(
            r,
            Rect {
                x: 3840.0 - 560.0,
                y: 100.0,
                w: 560.0,
                h: 350.0
            }
        );
    }

    #[test]
    fn clamp_pulls_a_straddling_rect_onto_the_screen_it_mostly_covers() {
        let laptop = Rect {
            x: -1512.0,
            y: 0.0,
            w: 1512.0,
            h: 982.0,
        };
        let straddle = Rect {
            x: -100.0,
            y: 10.0,
            w: 560.0,
            h: 350.0,
        };
        assert_eq!(clamp_to_screens(straddle, &[laptop, TV]).x, 0.0);
    }

    #[test]
    fn clamp_keeps_onscreen_rect() {
        let r = Rect {
            x: 100.0,
            y: 100.0,
            w: 560.0,
            h: 350.0,
        };
        assert_eq!(clamp_to_screens(r, &[TV]), r);
    }

    #[test]
    fn clamp_shrinks_a_rect_bigger_than_the_screen() {
        let small = Rect {
            x: 0.0,
            y: 0.0,
            w: 300.0,
            h: 200.0,
        };
        let r = clamp_to_screens(
            Rect {
                x: 0.0,
                y: 0.0,
                w: 800.0,
                h: 500.0,
            },
            &[small],
        );
        assert_eq!(r, small);
    }

    #[test]
    fn spots_round_trip_json() {
        let s = Spots {
            talk: Some(Rect {
                x: 1.0,
                y: 2.0,
                w: 3.0,
                h: 4.0,
            }),
            aside: None,
            ..Spots::default()
        };
        let json = s.to_json();
        assert!(json.contains("\"version\":1"), "{json}");
        assert_eq!(Spots::from_json(&json), s);
    }

    const LAPTOP: Rect = Rect {
        x: 0.0,
        y: 0.0,
        w: 1440.0,
        h: 900.0,
    };

    #[test]
    fn placing_a_popup_is_not_a_move_to_remember() {
        let placed = Rect {
            x: 24.0,
            y: 776.0,
            w: 340.0,
            h: 100.0,
        };
        // The Moved/Resized events cooee's own placement fires (rounded through physical pixels).
        assert!(!moved_by_hand(
            Rect {
                x: 24.4,
                y: 775.6,
                ..placed
            },
            Some(placed)
        ));
        assert!(moved_by_hand(Rect { x: 300.0, ..placed }, Some(placed)));
        assert!(moved_by_hand(placed, None), "never placed: a real move");
    }

    #[test]
    fn controls_default_is_bottom_left_inset() {
        assert_eq!(
            default_controls(LAPTOP, CONTROLS_SIZE),
            Rect {
                x: 24.0,
                y: 900.0 - 24.0 - 220.0,
                w: 440.0,
                h: 220.0
            }
        );
    }

    #[test]
    fn controls_dock_flush_to_the_right_of_faces_top_aligned() {
        let talk = Rect {
            x: 1640.0,
            y: 25.0,
            w: 560.0,
            h: 350.0,
        };
        assert_eq!(
            dock_controls(talk, (443.0, 222.0), &[TV]),
            Rect {
                x: 2200.0,
                y: 25.0,
                w: 443.0,
                h: 222.0
            }
        );
    }

    #[test]
    fn controls_dock_left_when_there_is_no_room_on_the_right() {
        let aside = default_aside(
            TV,
            Size {
                width: 360,
                height: 225,
            },
        );
        let r = dock_controls(aside, CONTROLS_SIZE, &[TV]);
        assert_eq!(r.x, aside.x - CONTROLS_SIZE.0);
        assert_eq!(r.y, aside.y);
    }

    #[test]
    fn the_room_on_the_right_is_measured_on_the_faces_screen() {
        let laptop = Rect {
            x: 3840.0,
            y: 0.0,
            w: 1512.0,
            h: 982.0,
        };
        // Faces at the TV's right edge: the laptop beyond doesn't count as room.
        let faces = Rect {
            x: 3840.0 - 560.0,
            y: 100.0,
            w: 560.0,
            h: 350.0,
        };
        let r = dock_controls(faces, CONTROLS_SIZE, &[TV, laptop]);
        assert_eq!(r.x, faces.x - CONTROLS_SIZE.0);
    }

    #[test]
    fn share_default_is_centred() {
        assert_eq!(
            default_share(LAPTOP),
            Rect {
                x: 240.0,
                y: 150.0,
                w: 960.0,
                h: 600.0
            }
        );
    }

    #[test]
    fn share_sizes_are_shares_of_its_screen_keeping_the_centre() {
        let centred = default_share(LAPTOP);
        let r = share_sized(centred, ShareSize::Medium, &[LAPTOP]);
        assert_eq!(
            r,
            Rect {
                x: 360.0,
                y: 225.0,
                w: 720.0,
                h: 450.0
            }
        );
        assert_eq!(share_sized(centred, ShareSize::Fill, &[LAPTOP]), LAPTOP);
    }

    #[test]
    fn a_share_size_near_an_edge_stays_on_its_screen() {
        let corner = Rect {
            x: 1200.0,
            y: 700.0,
            w: 240.0,
            h: 200.0,
        };
        let r = share_sized(corner, ShareSize::Large, &[LAPTOP]);
        assert_eq!((r.w, r.h), (1080.0, 675.0));
        assert_eq!((r.x + r.w, r.y + r.h), (1440.0, 900.0));
    }

    #[test]
    fn share_sizes_use_the_screen_the_window_is_on() {
        let on_tv = Rect {
            x: 1500.0,
            y: 100.0,
            w: 960.0,
            h: 600.0,
        };
        let laptop_left = Rect {
            x: -1440.0,
            ..LAPTOP
        };
        let r = share_sized(on_tv, ShareSize::Small, &[laptop_left, TV]);
        assert_eq!((r.w, r.h), (1280.0, 720.0));
    }

    #[test]
    fn the_minimised_share_tucks_into_its_screens_bottom_right() {
        let r = share_tile(default_share(LAPTOP), &[LAPTOP]);
        assert_eq!(
            r,
            Rect {
                x: 1440.0 - SHARE_TILE.0 - EDGE_INSET,
                y: 900.0 - SHARE_TILE.1 - EDGE_INSET,
                w: SHARE_TILE.0,
                h: SHARE_TILE.1
            }
        );
    }

    #[test]
    fn share_sizes_are_named_by_the_toolbar() {
        for (name, size) in [
            ("small", ShareSize::Small),
            ("medium", ShareSize::Medium),
            ("large", ShareSize::Large),
            ("fill", ShareSize::Fill),
        ] {
            assert_eq!(ShareSize::named(name), Some(size));
        }
        assert_eq!(ShareSize::named("minimise"), None);
    }

    #[test]
    fn a_v1_file_without_popup_spots_still_loads() {
        let s = Spots::from_json(r#"{"version":1,"talk":{"x":1,"y":2,"w":3,"h":4},"aside":null}"#);
        assert_eq!(s.talk.map(|r| r.w), Some(3.0));
        assert_eq!(s.share, None);
        assert_eq!(s.controls_size, None);
    }

    #[test]
    fn the_controls_size_round_trips() {
        let s = Spots {
            controls_size: Some((443.0, 222.0)),
            ..Spots::default()
        };
        assert_eq!(Spots::from_json(&s.to_json()), s);
    }

    #[test]
    fn unreadable_spots_json_is_empty() {
        assert_eq!(Spots::from_json("not json"), Spots::default());
        assert_eq!(Spots::from_json("{\"version\":99}"), Spots::default());
    }
}

#[cfg(test)]
mod property_tests {
    use super::*;
    use proptest::prelude::*;

    /// 1 to 3 screens side by side, left to right, of mixed sizes and vertical offsets.
    fn screens() -> impl Strategy<Value = Vec<Rect>> {
        (
            -4000i32..0,
            prop::collection::vec((800i32..4000, 600i32..2400, -500i32..500), 1..=3),
        )
            .prop_map(|(mut x, dims)| {
                dims.into_iter()
                    .map(|(w, h, y)| {
                        let s = Rect {
                            x: x.into(),
                            y: y.into(),
                            w: w.into(),
                            h: h.into(),
                        };
                        x += w;
                        s
                    })
                    .collect()
            })
    }

    fn rect() -> impl Strategy<Value = Rect> {
        (-9000i32..12000, -4000i32..5000, 1i32..5000, 1i32..3000).prop_map(|(x, y, w, h)| Rect {
            x: x.into(),
            y: y.into(),
            w: w.into(),
            h: h.into(),
        })
    }

    /// Wholly inside `s`, to within float rounding (a fractional share size rounds by an ulp).
    fn within(r: Rect, s: &Rect) -> bool {
        const EPS: f64 = 1e-6;
        r.x >= s.x - EPS
            && r.y >= s.y - EPS
            && r.x + r.w <= s.x + s.w + EPS
            && r.y + r.h <= s.y + s.h + EPS
    }

    fn on_one_screen(r: Rect, screens: &[Rect]) -> bool {
        screens.iter().any(|s| within(r, s))
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(64))]

        #[test]
        fn clamp_to_screens_is_idempotent_and_on_screen(r in rect(), screens in screens()) {
            let c = clamp_to_screens(r, &screens);
            prop_assert!(on_one_screen(c, &screens), "{c:?} on {screens:?}");
            prop_assert_eq!(clamp_to_screens(c, &screens), c);
        }

        #[test]
        fn clamp_leaves_an_on_screen_rect_alone(
            r in rect(),
            screens in screens(),
            pick in any::<prop::sample::Index>(),
            (fx, fy) in (0.0..=1.0f64, 0.0..=1.0f64),
        ) {
            let s = *pick.get(&screens);
            let (w, h) = (r.w.min(s.w), r.h.min(s.h));
            let inside = Rect {
                x: (s.x + fx * (s.w - w)).floor(),
                y: (s.y + fy * (s.h - h)).floor(),
                w,
                h,
            };
            prop_assert_eq!(clamp_to_screens(inside, &screens), inside);
        }

        #[test]
        fn share_sizes_and_the_tile_stay_on_one_screen(r in rect(), screens in screens()) {
            for size in [ShareSize::Small, ShareSize::Medium, ShareSize::Large, ShareSize::Fill] {
                let sized = share_sized(r, size, &screens);
                prop_assert!(on_one_screen(sized, &screens), "{size:?}: {sized:?}");
            }
            let tile = share_tile(r, &screens);
            prop_assert!(on_one_screen(tile, &screens), "tile: {tile:?}");
        }

        #[test]
        fn the_docked_controls_sit_flush_on_one_screen(
            faces in rect(),
            screens in screens(),
            size in (100i32..900, 80i32..500),
        ) {
            let faces = clamp_to_screens(faces, &screens);
            let w = f64::from(size.0);
            let docked = dock_controls(faces, (w, size.1.into()), &screens);
            prop_assert!(on_one_screen(docked, &screens), "{docked:?}");
            let s = screen_of(faces, &screens).unwrap();
            if faces.x + faces.w + w <= s.x + s.w {
                prop_assert_eq!(docked.x, faces.x + faces.w, "flush right of {:?}", faces);
            } else if faces.x - w >= s.x {
                prop_assert_eq!(docked.x + docked.w, faces.x, "flush left of {:?}", faces);
            }
        }
    }
}
