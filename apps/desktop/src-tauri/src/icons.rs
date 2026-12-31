// Copyright 2026 Andreas Huber
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//      http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.
//
// Author: Andreas Huber

//! Draws the icon of each state: a shield with a mark. The marks differ as well as the colours, so that it can be read
//! without seeing colours.

use tauri::image::Image;

use nuskuwatch_core::state::State;

const SIZE: usize = 44;
/// Samples per pixel and direction, for smooth edges.
const SAMPLES: usize = 4;

type Point = (f32, f32);

pub fn icon(state: State) -> Image<'static> {
    let mut pixels = Vec::with_capacity(SIZE * SIZE * 4);
    let [red, green, blue] = colour(state);
    let (shield, flame) = (shield(), flame());
    for y in 0..SIZE {
        for x in 0..SIZE {
            let mut hits = 0;
            for sample in 0..SAMPLES * SAMPLES {
                let at = |pixel: usize, step: usize| {
                    let position = pixel as f32 + (step as f32 + 0.5) / SAMPLES as f32;
                    // From 0 to 100, as in docs/icon.svg.
                    position / SIZE as f32 * 100.0
                };
                let point = (at(x, sample % SAMPLES), at(y, sample / SAMPLES));
                let covered = match state {
                    // Only the outline.
                    State::Unknown => {
                        let inner = (
                            50.0 + (point.0 - 50.0) / 0.76,
                            50.0 + (point.1 - 50.0) / 0.78,
                        );
                        inside(&shield, point) && !inside(&shield, inner)
                    }
                    State::Ok => inside(&shield, point) && !inside(&flame, point),
                    _ => inside(&shield, point) && !marked(state, point),
                };
                hits += usize::from(covered);
            }
            let alpha = (hits * 255 / (SAMPLES * SAMPLES)) as u8;
            pixels.extend([red, green, blue, alpha]);
        }
    }
    Image::new_owned(pixels, SIZE as u32, SIZE as u32)
}

/// Readable on a light and on a dark menu bar.
fn colour(state: State) -> [u8; 3] {
    match state {
        State::Ok => [0x2f, 0xa3, 0x5b],
        State::Warning => [0xe0, 0x9a, 0x16],
        State::Down => [0xdc, 0x3b, 0x30],
        State::Unknown | State::Paused => [0x8b, 0x90, 0x9a],
    }
}

/// The marks of straight lines.
fn marked(state: State, (x, y): Point) -> bool {
    let (x, y) = (x - 50.0, y - 48.0);
    match state {
        // An exclamation mark.
        State::Warning => x.abs() < 6.5 && ((-27.0..8.0).contains(&y) || (15.0..28.0).contains(&y)),
        // A cross.
        State::Down => x.abs().max(y.abs()) < 21.0 && ((x - y).abs() < 9.0 || (x + y).abs() < 9.0),
        // Two bars.
        State::Paused => (6.0..18.0).contains(&x.abs()) && y.abs() < 21.0,
        State::Ok | State::Unknown => false,
    }
}

fn shield() -> Vec<Point> {
    let mut points = vec![(50.0, 3.0), (90.0, 17.0), (90.0, 48.0)];
    curve(&mut points, (90.0, 72.0), (73.0, 89.0), (50.0, 97.0));
    curve(&mut points, (27.0, 89.0), (10.0, 72.0), (10.0, 48.0));
    points.push((10.0, 17.0));
    points
}

/// Larger than in the logo, because it has to be seen at the size of a letter.
fn flame() -> Vec<Point> {
    let mut points = vec![(50.0, 18.0)];
    curve(&mut points, (60.0, 33.0), (72.0, 43.0), (72.0, 58.0));
    curve(&mut points, (72.0, 70.0), (62.0, 80.0), (50.0, 80.0));
    curve(&mut points, (38.0, 80.0), (28.0, 70.0), (28.0, 58.0));
    curve(&mut points, (28.0, 49.0), (33.0, 44.0), (38.0, 38.0));
    curve(&mut points, (40.0, 44.0), (43.0, 46.0), (46.0, 44.0));
    curve(&mut points, (49.0, 37.0), (46.0, 28.0), (50.0, 18.0));
    points
}

/// A cubic Bézier curve from the last point on.
fn curve(points: &mut Vec<Point>, a: Point, b: Point, end: Point) {
    const STEPS: usize = 12;
    let start = points[points.len() - 1];
    for step in 1..=STEPS {
        let t = step as f32 / STEPS as f32;
        let u = 1.0 - t;
        let at = |start: f32, a: f32, b: f32, end: f32| {
            u * u * u * start + 3.0 * u * u * t * a + 3.0 * u * t * t * b + t * t * t * end
        };
        points.push((at(start.0, a.0, b.0, end.0), at(start.1, a.1, b.1, end.1)));
    }
}

/// Counts the edges to the right of the point.
fn inside(shape: &[Point], (x, y): Point) -> bool {
    let next = shape.iter().cycle().skip(1);
    let crossed = shape
        .iter()
        .zip(next)
        .filter(|(a, b)| (a.1 > y) != (b.1 > y) && x < a.0 + (y - a.1) / (b.1 - a.1) * (b.0 - a.0));
    crossed.count() % 2 == 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_state_has_a_shape_of_its_own() {
        let states = [
            State::Ok,
            State::Warning,
            State::Down,
            State::Unknown,
            State::Paused,
        ];
        let shape = |state| -> Vec<u8> {
            let icon = icon(state);
            icon.rgba().iter().skip(3).step_by(4).copied().collect()
        };
        for (index, state) in states.iter().enumerate() {
            for other in &states[index + 1..] {
                let (a, b) = (shape(*state), shape(*other));
                let different = a.iter().zip(&b).filter(|(a, b)| a.abs_diff(**b) > 128);
                assert!(different.count() > SIZE * SIZE / 20, "{state:?} {other:?}");
            }
        }
    }
}
