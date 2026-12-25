//! Where the widget goes on the screen. All values are physical pixels.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Rect {
    fn right(&self) -> i32 {
        self.x + self.width
    }

    fn bottom(&self) -> i32 {
        self.y + self.height
    }

    /// Squared distance from a point to this area. Zero when the point is inside.
    pub fn distance(&self, x: i32, y: i32) -> i64 {
        let dx = i64::from((self.x - x).max(x - self.right()).max(0));
        let dy = i64::from((self.y - y).max(y - self.bottom()).max(0));
        dx * dx + dy * dy
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    Left,
    Right,
}

/// The top corner that stays in place when the widget opens, closes or changes width.
/// It is kept even if the open list has to move to fit, so closing returns the pill to its spot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Anchor {
    pub x: i32,
    pub y: i32,
    pub side: Side,
}

impl Anchor {
    pub fn top_right(area: Rect) -> Self {
        Self {
            x: area.right(),
            y: area.y,
            side: Side::Right,
        }
    }

    /// Anchors to the side of the screen that the widget is closest to.
    pub fn of(widget: Rect, area: Rect) -> Self {
        let right_side = widget.x + widget.width / 2 > area.x + area.width / 2;
        let (x, side) = if right_side {
            (widget.right(), Side::Right)
        } else {
            (widget.x, Side::Left)
        };
        Self { x, y: widget.y, side }
    }

    /// Places a widget of this size at the anchor, moved as little as needed to fit the area.
    pub fn place(&self, width: i32, height: i32, area: Rect) -> Rect {
        let x = match self.side {
            Side::Left => self.x,
            Side::Right => self.x - width,
        };
        Rect {
            x: x.min(area.right() - width).max(area.x),
            y: self.y.min(area.bottom() - height).max(area.y),
            width,
            height,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = Rect {
        x: 0,
        y: 0,
        width: 1920,
        height: 1040,
    };

    #[test]
    fn starts_top_right() {
        assert_eq!(
            Anchor::top_right(AREA).place(200, 70, AREA),
            Rect {
                x: 1720,
                y: 0,
                width: 200,
                height: 70
            }
        );
    }

    #[test]
    fn opening_and_closing_returns_to_the_same_spot() {
        for pill in [
            Rect {
                x: 1500,
                y: 900,
                width: 200,
                height: 70,
            },
            Rect {
                x: 30,
                y: 960,
                width: 200,
                height: 70,
            },
            Rect {
                x: 900,
                y: 10,
                width: 200,
                height: 70,
            },
        ] {
            let anchor = Anchor::of(pill, AREA);
            let open = anchor.place(424, 500, AREA);
            assert!(open.x >= 0 && open.right() <= 1920 && open.y >= 0 && open.bottom() <= 1040);
            assert_eq!(anchor.place(200, 70, AREA), pill);
        }
    }

    #[test]
    fn the_right_edge_stays_put_when_the_width_changes() {
        let anchor = Anchor::of(
            Rect {
                x: 1600,
                y: 10,
                width: 200,
                height: 70,
            },
            AREA,
        );
        assert_eq!(anchor.place(260, 70, AREA).right(), 1800);
    }

    #[test]
    fn comes_back_on_screen() {
        let anchor = Anchor {
            x: 5000,
            y: -400,
            side: Side::Left,
        };
        assert_eq!(
            anchor.place(200, 70, AREA),
            Rect {
                x: 1720,
                y: 0,
                width: 200,
                height: 70
            }
        );
        // A second screen to the left has negative coordinates.
        let left = Rect {
            x: -1920,
            y: 0,
            width: 1920,
            height: 1040,
        };
        assert_eq!(
            Anchor {
                x: -2000,
                y: 5,
                side: Side::Left
            }
            .place(200, 70, left)
            .x,
            -1920
        );
    }

    #[test]
    fn too_large_a_widget_keeps_its_top_left_visible() {
        let r = Anchor::top_right(AREA).place(400, 2000, AREA);
        assert_eq!(r.y, 0);
    }

    #[test]
    fn distance_is_zero_inside() {
        assert_eq!(AREA.distance(10, 10), 0);
        assert_eq!(AREA.distance(1923, 1044), 25);
    }
}
