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

//! Draws the icon of each state. The shapes differ as well, so that it can be read without seeing colours.

use tauri::image::Image;

use crate::state::State;

const SIZE: usize = 44;
/// Samples per pixel and direction, for smooth edges.
const SAMPLES: usize = 4;

pub fn icon(state: State) -> Image<'static> {
    let mut pixels = Vec::with_capacity(SIZE * SIZE * 4);
    let [red, green, blue] = colour(state);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let mut hits = 0;
            for sample in 0..SAMPLES * SAMPLES {
                let at = |pixel: usize, step: usize| {
                    let position = pixel as f32 + (step as f32 + 0.5) / SAMPLES as f32;
                    // From -1 to 1, with 0 in the middle.
                    position / SIZE as f32 * 2.0 - 1.0
                };
                hits += usize::from(covers(
                    state,
                    at(x, sample % SAMPLES),
                    at(y, sample / SAMPLES),
                ));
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

fn covers(state: State, x: f32, y: f32) -> bool {
    let radius = x.hypot(y);
    match state {
        // A disc.
        State::Ok => radius < 0.72,
        // A triangle with an exclamation mark.
        State::Warning => {
            let inside = y < 0.72 && y > -0.82 && x.abs() < (y + 0.82) * 0.58;
            let mark = x.abs() < 0.1 && ((-0.3..0.25).contains(&y) || (0.38..0.56).contains(&y));
            inside && !mark
        }
        // A square with a cross.
        State::Down => {
            let cross = x.abs() < 0.48 && ((x - y).abs() < 0.17 || (x + y).abs() < 0.17);
            x.abs().max(y.abs()) < 0.78 && !(cross && y.abs() < 0.48)
        }
        // A ring.
        State::Unknown => (0.48..0.72).contains(&radius),
        // Two bars.
        State::Paused => (0.18..0.5).contains(&x.abs()) && y.abs() < 0.62,
    }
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
