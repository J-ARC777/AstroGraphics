# NOISE

[All nodes](README.md)

## BANDING REDUCTION

Smooths the steps of a gradient, such as a sky after a strong stretch of 8 or 16 bit data, and adds a little dither so that they do not come back. Only areas that differ from their surroundings by less than the threshold change; edges and stars stay.

- Console name: `banding_reduction`
- In: image, mask (optional, where the node works)
- Out: image, with the channels of its input
- Search words: posterize steps gradient dither smooth deband

| Parameter | Values |
| --- | --- |
| threshold | 0.0000 to 0.0500, default 0.0100 |
| radius | 1 to 32, default 8 |
| dither | 0.00 to 1.00, default 0.50 |

## COSMETIC CORRECTION

Replaces hot and cold pixels with the middle of their eight neighbors, and leaves every other pixel as it is, unlike MEDIAN. A pixel counts as hot when it is brighter than that middle by more than hot times the noise, and cold likewise. 0 turns either off. It measures the noise by itself.

- Console name: `cosmetic_correction`
- In: image, mask (optional, where the node works)
- Out: image, with the channels of its input
- Search words: hot pixels cold dead defect outlier clean

| Parameter | Values |
| --- | --- |
| hot | 0.0 to 30.0, default 8.0 |
| cold | 0.0 to 30.0, default 8.0 |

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
