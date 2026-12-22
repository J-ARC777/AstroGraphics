# ANALYSIS

[All nodes](README.md)

## STAR DETECT

Finds stars and measures their size and brightness.

- Console name: `star_detect`
- In: image
- Out: stars (from Star Detect)
- Search words: points fwhm find

| Parameter | Values |
| --- | --- |
| threshold | 2.0 to 50.0, default 6.0 |
| smallest | 0.5 to 10.0, default 1.5 |
| largest | 2.0 to 60.0, default 20.0 |

## STATISTICS

Shows the lowest, middle, mean and highest value of each channel in its properties, from a small copy of the image. The image goes through unchanged.

- Console name: `statistics`
- In: image
- Out: image, with the channels of its input
- Search words: mean median min max measure numbers info

## NOISE ESTIMATE

Shows how strong the noise of each channel is (its standard deviation, from the finest detail), and the signal to noise of the middle value. Measured at the size the viewer cooks; full size has more noise.

- Console name: `noise_estimate`
- In: image
- Out: image, with the channels of its input
- Search words: sigma snr measure numbers
