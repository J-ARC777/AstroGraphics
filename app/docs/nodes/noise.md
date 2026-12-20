# NOISE

[All nodes](README.md)

## NOISE REDUCTION

Takes off noise on each scale. It measures the noise by itself.

- Console name: `noise_reduction`
- In: image, mask (optional, where the node works)
- Out: image, with the channels of its input
- Search words: denoise wavelet smooth luminance chroma

| Parameter | Values |
| --- | --- |
| luminance | 0.0 to 7.0, default 2.0 |
| color | 0.0 to 7.0, default 3.0 |
| scales | 1 to 6, default 4 |

## MEDIAN

Takes the middle value nearby. Removes hot pixels.

- Console name: `median`
- In: image, mask (optional, where the node works)
- Out: image, with the channels of its input
- Search words: despeckle cosmetic

| Parameter | Values |
| --- | --- |
| radius | 1 to 3, default 1 |

## ADD NOISE

Adds grain. The same seed gives the same grain.

- Console name: `add_noise`
- In: image, mask (optional, where the node works)
- Out: image, with the channels of its input
- Search words: grain film dither

| Parameter | Values |
| --- | --- |
| amount | 0.0000 to 0.2500, default 0.0200 |
| shape | Gaussian / Uniform; default gaussian |
| color | Mono / Color; default mono |
| seed | 0 to 999, default 1 |
