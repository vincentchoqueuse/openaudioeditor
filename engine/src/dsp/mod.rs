// dsp/ — in-place processing of planar f32 buffers (one Vec per channel). Every function is pure DSP, testable
// without a browser; the project applies them to a rendered copy of a range, never to a source.
pub mod biquad;
pub mod decimate;
pub mod denoise;
pub mod design;
pub mod dynamics;
pub mod fade;
pub mod gain;
pub mod loudness;
pub mod normalize;
pub mod resample;
pub mod silence;
pub mod spectral;
pub mod stereo;

/// dB to linear amplitude.
pub fn db2lin(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

/// Linear amplitude to dB (−inf for 0).
pub fn lin2db(x: f32) -> f32 {
    20.0 * x.log10()
}
