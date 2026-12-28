//! Frame-by-frame animation timeline, sparse cel storage, onion skin, and playback for FORGE 0.3.

use forge_raster::TileGrid;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// 2D Camera keyframe for pan, zoom, and handheld shake across timeline frames.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Camera2DKeyframe {
    pub frame: u32,
    pub pan: [f32; 2],
    pub zoom: f32,
    pub shake: f32,
}

/// Timeline configuration stored in a document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TimelineConfig {
    pub fps: f32,
    pub frame_count: u32,
    pub current_frame: u32,
    pub onion_skin_enabled: bool,
    #[serde(default)]
    pub pinned_ref_frame: Option<u32>,
    #[serde(default)]
    pub camera_keyframes: Vec<Camera2DKeyframe>,
    #[serde(default)]
    pub beat_markers: Vec<u32>,
    #[serde(skip)]
    pub is_playing: bool,
}

impl Default for TimelineConfig {
    fn default() -> Self {
        Self {
            fps: 12.0,
            frame_count: 12,
            current_frame: 0,
            onion_skin_enabled: false,
            pinned_ref_frame: None,
            camera_keyframes: Vec::new(),
            beat_markers: Vec::new(),
            is_playing: false,
        }
    }
}

impl TimelineConfig {
    /// Insert or update a 2D camera keyframe at `frame`.
    pub fn insert_camera_keyframe(&mut self, frame: u32, pan: [f32; 2], zoom: f32, shake: f32) {
        if let Some(existing) = self.camera_keyframes.iter_mut().find(|k| k.frame == frame) {
            existing.pan = pan;
            existing.zoom = zoom.clamp(0.1, 8.0);
            existing.shake = shake.max(0.0);
        } else {
            self.camera_keyframes.push(Camera2DKeyframe {
                frame,
                pan,
                zoom: zoom.clamp(0.1, 8.0),
                shake: shake.max(0.0),
            });
            self.camera_keyframes.sort_by_key(|k| k.frame);
        }
    }

    /// Toggle an audio/beat marker at `frame`.
    pub fn toggle_beat_marker(&mut self, frame: u32) {
        if let Some(pos) = self.beat_markers.iter().position(|&f| f == frame) {
            self.beat_markers.remove(pos);
        } else {
            self.beat_markers.push(frame);
            self.beat_markers.sort_unstable();
        }
    }

    /// Evaluate interpolated `(pan_x, pan_y, zoom)` at `frame` with deterministic handheld shake.
    #[must_use]
    pub fn camera_at_frame(&self, frame: u32) -> ([f32; 2], f32) {
        if self.camera_keyframes.is_empty() {
            return ([0.0, 0.0], 1.0);
        }
        let (mut pan, zoom, shake) =
            if self.camera_keyframes.len() == 1 || frame <= self.camera_keyframes[0].frame {
                let k = self.camera_keyframes[0];
                (k.pan, k.zoom, k.shake)
            } else {
                let last = self.camera_keyframes[self.camera_keyframes.len() - 1];
                if frame >= last.frame {
                    (last.pan, last.zoom, last.shake)
                } else {
                    let mut res = ([0.0, 0.0], 1.0, 0.0);
                    for pair in self.camera_keyframes.windows(2) {
                        let a = pair[0];
                        let b = pair[1];
                        if frame >= a.frame && frame <= b.frame {
                            let span = (b.frame - a.frame).max(1) as f32;
                            let t = (frame - a.frame) as f32 / span;
                            let s = t * t * (3.0 - 2.0 * t);
                            res = (
                                [
                                    a.pan[0] + (b.pan[0] - a.pan[0]) * s,
                                    a.pan[1] + (b.pan[1] - a.pan[1]) * s,
                                ],
                                a.zoom + (b.zoom - a.zoom) * s,
                                a.shake + (b.shake - a.shake) * s,
                            );
                            break;
                        }
                    }
                    res
                }
            };
        if shake > 0.0 {
            let f = frame as f32;
            pan[0] += (f * 1.73).sin() * shake;
            pan[1] += (f * 2.31).cos() * shake;
        }
        (pan, zoom)
    }
}

/// Sparse frame-by-frame raster cel storage.
///
/// Frames are allocated lazily on demand so blank frames consume zero memory.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AnimationTrack {
    frames: BTreeMap<u32, TileGrid>,
}

impl AnimationTrack {
    /// Read-only access to a frame's [`TileGrid`], if it has artwork.
    #[must_use]
    pub fn get_frame(&self, frame: u32) -> Option<&TileGrid> {
        self.frames.get(&frame)
    }

    /// Mutable access to a frame's [`TileGrid`], allocating it lazily if missing.
    pub fn get_or_alloc_frame_mut(&mut self, frame: u32) -> &mut TileGrid {
        self.frames.entry(frame).or_default()
    }

    /// Returns `true` if `frame` has at least one allocated tile.
    #[must_use]
    pub fn has_content_at(&self, frame: u32) -> bool {
        self.frames
            .get(&frame)
            .is_some_and(|g| g.allocated_tile_count() > 0)
    }

    /// Total resident CPU raster bytes across all frames in this track.
    #[must_use]
    pub fn resident_bytes(&self) -> usize {
        self.frames.values().map(TileGrid::resident_bytes).sum()
    }

    /// Iterate over all non-empty frames.
    pub fn iter_frames(&self) -> impl Iterator<Item = (&u32, &TileGrid)> {
        self.frames.iter()
    }
}

/// Accumulates frame delta-time for smooth FPS playback.
#[derive(Debug, Default)]
pub struct PlaybackClock {
    accum_secs: f32,
}

impl PlaybackClock {
    /// Advance playback by `dt_secs`, returning `true` if `current_frame` changed.
    pub fn advance(&mut self, dt_secs: f32, timeline: &mut TimelineConfig) -> bool {
        if !timeline.is_playing || timeline.fps <= 0.0 || timeline.frame_count == 0 {
            self.accum_secs = 0.0;
            return false;
        }
        let frame_dur = 1.0 / timeline.fps.clamp(1.0, 60.0);
        self.accum_secs += dt_secs.min(0.25);
        if self.accum_secs >= frame_dur {
            self.accum_secs -= frame_dur;
            timeline.current_frame = (timeline.current_frame + 1) % timeline.frame_count;
            return true;
        }
        false
    }
}

/// A timed keyframe value for motion graphics and transform animation.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Keyframe<T> {
    pub frame: u32,
    pub value: T,
}

/// Linearly interpolate `f32` keyframes sorted by `frame`.
#[must_use]
pub fn sample_keyframes_f32(keyframes: &[Keyframe<f32>], frame: u32, default: f32) -> f32 {
    if keyframes.is_empty() {
        return default;
    }
    if frame <= keyframes[0].frame {
        return keyframes[0].value;
    }
    for win in keyframes.windows(2) {
        let a = win[0];
        let b = win[1];
        if frame <= b.frame && b.frame > a.frame {
            let t = (frame - a.frame) as f32 / (b.frame - a.frame) as f32;
            return a.value + (b.value - a.value) * t;
        }
    }
    keyframes.last().map_or(default, |k| k.value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playback_clock_advances_frames_and_wraps() {
        let mut timeline = TimelineConfig {
            fps: 10.0,
            frame_count: 3,
            current_frame: 0,
            onion_skin_enabled: false,
            is_playing: true,
            ..Default::default()
        };
        let mut clock = PlaybackClock::default();
        assert!(!clock.advance(0.05, &mut timeline));
        assert!(clock.advance(0.06, &mut timeline));
        assert_eq!(timeline.current_frame, 1);
        assert!(clock.advance(0.11, &mut timeline));
        assert_eq!(timeline.current_frame, 2);
        assert!(clock.advance(0.11, &mut timeline));
        assert_eq!(timeline.current_frame, 0);
    }
}
