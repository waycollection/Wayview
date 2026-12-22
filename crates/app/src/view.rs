//! Where the picture is in the window: how large, and moved how far. In the screen's own
//! pixels, so a picture at 100% is drawn dot for dot.

/// The most and least a picture can be zoomed, beside fitting the window.
const MOST: f64 = 32.;
const LEAST: f64 = 0.02;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    /// Screen pixels per picture pixel.
    pub scale: f64,
    /// The picture's middle, from the middle of the space for it.
    pub x: f64,
    pub y: f64,
}

/// What the picture is drawn in.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Space {
    /// The window.
    pub width: f64,
    pub height: f64,
    /// Kept free for the controls, when the picture fits.
    pub top: f64,
    pub bottom: f64,
    pub sides: f64,
}

impl Space {
    /// The middle of the free part.
    pub fn middle(&self) -> (f64, f64) {
        (self.width / 2., (self.top + self.height - self.bottom) / 2.)
    }

    /// The scale at which a picture fits: never enlarged.
    pub fn fit(&self, picture: (u32, u32)) -> f64 {
        let across = (self.width - 2. * self.sides).max(1.) / picture.0 as f64;
        let down = (self.height - self.top - self.bottom).max(1.) / picture.1 as f64;
        across.min(down).min(1.)
    }
}

impl Place {
    pub fn fitting(space: &Space, picture: (u32, u32)) -> Self {
        Self { scale: space.fit(picture), x: 0., y: 0. }
    }

    /// Zoomed `by` times, keeping what's under `(x, y)` (from the space's middle) where it is.
    pub fn zoomed(self, by: f64, (x, y): (f64, f64), space: &Space, picture: (u32, u32)) -> Self {
        let least = LEAST.min(space.fit(picture));
        let scale = (self.scale * by).clamp(least, MOST);
        let by = scale / self.scale;
        Self { scale, x: x - (x - self.x) * by, y: y - (y - self.y) * by }.kept_in(space, picture)
    }

    pub fn moved(self, x: f64, y: f64, space: &Space, picture: (u32, u32)) -> Self {
        Self { x: self.x + x, y: self.y + y, ..self }.kept_in(space, picture)
    }

    /// Not dragged out of sight: a picture smaller than the window stays in the middle, a larger
    /// one can't leave a gap at an edge it could cover, but can clear the controls.
    pub fn kept_in(self, space: &Space, picture: (u32, u32)) -> Self {
        let (middle_x, middle_y) = space.middle();
        let keep = |at: f64, length: f64, before: f64, after: f64, margins: (f64, f64)| {
            if length <= before + after - margins.0 - margins.1 {
                0.
            } else {
                // The far edge at the end of the space at least, the near one at its start.
                let (low, high) = (after - margins.1 - length / 2., length / 2. - (before - margins.0));
                at.clamp(low.min(high), high.max(low))
            }
        };
        let (width, height) = (picture.0 as f64 * self.scale, picture.1 as f64 * self.scale);
        Self {
            x: keep(self.x, width, middle_x, space.width - middle_x, (space.sides, space.sides)),
            y: keep(self.y, height, middle_y, space.height - middle_y, (space.top, space.bottom)),
            ..self
        }
    }

    /// Part of the way to `to`. A point both keep still stays still all the way.
    pub fn toward(self, to: Self, part: f64) -> Self {
        let mix = |a: f64, b: f64| a + (b - a) * part;
        Self { scale: mix(self.scale, to.scale), x: mix(self.x, to.x), y: mix(self.y, to.y) }
    }

    pub fn is_near(self, to: Self, picture: (u32, u32)) -> bool {
        let longer = picture.0.max(picture.1) as f64;
        (self.scale - to.scale).abs() * longer < 0.5 && (self.x - to.x).abs() < 0.5 && (self.y - to.y).abs() < 0.5
    }

    /// Left, top, width and height in the window, in whole screen pixels.
    pub fn bounds(self, space: &Space, picture: (u32, u32)) -> (f64, f64, f64, f64) {
        let (width, height) = ((picture.0 as f64 * self.scale).round().max(1.), (picture.1 as f64 * self.scale).round().max(1.));
        let (x, y) = space.middle();
        ((x + self.x - width / 2.).round(), (y + self.y - height / 2.).round(), width, height)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPACE: Space = Space { width: 1000., height: 800., top: 60., bottom: 100., sides: 20. };

    #[test]
    fn fits_between_the_controls_and_never_enlarges() {
        let place = Place::fitting(&SPACE, (4000, 1000));
        assert_eq!(place.scale, 0.24);
        assert_eq!(place.bounds(&SPACE, (4000, 1000)), (20., 260., 960., 240.));
        assert_eq!(Place::fitting(&SPACE, (100, 100)).scale, 1.);
    }

    #[test]
    fn zooming_keeps_the_point_under_the_pointer() {
        let picture = (4000, 4000);
        let start = Place { scale: 1., x: 30., y: -40. };
        let point = (200., 150.);
        let under = |p: Place| ((point.0 - p.x) / p.scale, (point.1 - p.y) / p.scale);
        let zoomed = start.zoomed(2., point, &SPACE, picture);
        assert_eq!(zoomed.scale, 2.);
        assert_eq!(under(zoomed), under(start));
        // Halfway there too.
        let (a, b) = (under(start.toward(zoomed, 0.5)), under(start));
        assert!((a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9);
    }

    #[test]
    fn stays_in_sight() {
        let small = Place { scale: 1., x: 500., y: 500. }.kept_in(&SPACE, (100, 100));
        assert_eq!((small.x, small.y), (0., 0.));
        let picture = (3000, 3000);
        let far = Place { scale: 1., x: 1e6, y: 1e6 }.kept_in(&SPACE, picture);
        let (left, top, ..) = far.bounds(&SPACE, picture);
        assert_eq!((left, top), (20., 60.), "its top left corner clears the controls");
        let far = Place { scale: 1., x: -1e6, y: -1e6 }.kept_in(&SPACE, picture);
        let (left, top, width, height) = far.bounds(&SPACE, picture);
        assert_eq!((left + width, top + height), (980., 700.));
    }

    #[test]
    fn zoom_has_ends() {
        let picture = (1000, 1000);
        let place = Place::fitting(&SPACE, picture);
        assert_eq!(place.zoomed(1e9, (0., 0.), &SPACE, picture).scale, MOST);
        assert_eq!(place.zoomed(1e-9, (0., 0.), &SPACE, picture).scale, LEAST);
        // A picture so large that fitting it is smaller than the least.
        let huge = (100_000, 100_000);
        let fit = SPACE.fit(huge);
        assert!(fit < LEAST);
        assert_eq!(Place::fitting(&SPACE, huge).zoomed(0.1, (0., 0.), &SPACE, huge).scale, fit);
    }
}
