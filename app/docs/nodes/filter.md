# FILTER

[All nodes](README.md)

## STAR REDUCTION

Makes stars smaller or fainter. It finds small bright spots, up to star size, and shrinks them by up to the shrink radius or pulls them towards the sky around them. Nebulae and other large shapes stay. Works best after the stretch.

- Console name: `star_reduction`
- In: image, mask (optional, where the node works)
- Out: image, with the channels of its input
- Search words: stars smaller shrink reduce minimize morphological

| Parameter | Values |
| --- | --- |
| amount | 0.00 to 1.00, default 0.50 |
| star_size | 1 to 30, default 6 |
| shrink | 1 to 10, default 2 |
| threshold | 0.000 to 0.500, default 0.020 |
| mode | Shrink / Dim; default shrink |

## GAUSS BLUR

Smooths the image with a bell-shaped kernel.

- Console name: `gauss_blur`
- In: image, mask (optional, where the node works)
- Out: image, with the channels of its input
- Search words: gaussian smooth soften

| Parameter | Values |
| --- | --- |
| radius | 0.0 to 100.0, default 3.0 |

## STARNET

Removes stars with your own StarNet program. Runs only when you press RUN.

- Console name: `starnet`
- In: image, mask (optional, where the node works)
- Out: image, with the channels of its input
- Search words: starless stars remove ai

| Parameter | Values |
| --- | --- |
| input | Stretched / Linear; default stretched |
| output | Starless / Stars; default starless |
| stride | 256 / 128 / 64; default 256 |

## BOX BLUR

Averages a square around each pixel.

- Console name: `box_blur`
- In: image, mask (optional, where the node works)
- Out: image, with the channels of its input
- Search words: smooth

| Parameter | Values |
| --- | --- |
| radius | 0 to 100, default 3 |

## MOTION BLUR

Averages along a line.

- Console name: `motion_blur`
- In: image, mask (optional, where the node works)
- Out: image, with the channels of its input
- Search words: directional smear

| Parameter | Values |
| --- | --- |
| length | 0 to 200, default 20 |
| angle | -90.0 to 90.0, default 0.0 |

## RADIAL BLUR

Blurs towards a center (zoom), in percent of the distance, or around it (spin), in degrees.

- Console name: `radial_blur`
- In: image, mask (optional, where the node works)
- Out: image, with the channels of its input
- Search words: zoom spin rotate circular

| Parameter | Values |
| --- | --- |
| mode | Zoom / Spin; default zoom |
| amount | 0.0 to 30.0, default 5.0 |
| x | 0.000 to 1.000, default 0.500 |
| y | 0.000 to 1.000, default 0.500 |

## LENS BLUR

Blurs with a disc, as a lens out of focus does. Highlights keep bright, round shapes.

- Console name: `lens_blur`
- In: image, mask (optional, where the node works)
- Out: image, with the channels of its input
- Search words: bokeh defocus disc depth

| Parameter | Values |
| --- | --- |
| radius | 0.0 to 100.0, default 10.0 |
| highlights | 0.00 to 1.00, default 0.30 |

## SURFACE BLUR

Smooths areas and leaves edges alone.

- Console name: `surface_blur`
- In: image, mask (optional, where the node works)
- Out: image, with the channels of its input
- Search words: bilateral smooth edge

| Parameter | Values |
| --- | --- |
| radius | 1.0 to 12.0, default 4.0 |
| range | 0.001 to 0.500, default 0.050 |

## MINIMUM

Takes the darkest value nearby. Shrinks stars.

- Console name: `minimum`
- In: image, mask (optional, where the node works)
- Out: image, with the channels of its input
- Search words: erode morphology star reduction

| Parameter | Values |
| --- | --- |
| radius | 0 to 50, default 1 |

## MAXIMUM

Takes the brightest value nearby.

- Console name: `maximum`
- In: image, mask (optional, where the node works)
- Out: image, with the channels of its input
- Search words: dilate morphology

| Parameter | Values |
| --- | --- |
| radius | 0 to 50, default 1 |

## UNSHARP MASK

Sharpens by adding the difference from a blurred copy.

- Console name: `unsharp_mask`
- In: image, mask (optional, where the node works)
- Out: image, with the channels of its input
- Search words: sharpen detail

| Parameter | Values |
| --- | --- |
| radius | 0.3 to 50.0, default 2.0 |
| amount | 0.00 to 3.00, default 0.80 |
| threshold | 0.0000 to 0.1000, default 0.0000 |

## HIGH PASS

Keeps only structures smaller than the radius, around middle grey.

- Console name: `high_pass`
- In: image, mask (optional, where the node works)
- Out: image, with the channels of its input
- Search words: detail overlay

| Parameter | Values |
| --- | --- |
| radius | 0.3 to 100.0, default 5.0 |
| grey | 0.00 to 1.00, default 0.50 |

## WAVELET SHARPEN

Strengthens or weakens detail of each size by itself. 1 leaves it alone, 0 takes it out. Detail weaker than the noise setting is not strengthened; at 0 the noise grows too.

- Console name: `wavelet_sharpen`
- In: image, mask (optional, where the node works)
- Out: image, with the channels of its input
- Search words: atrous multiscale layers detail

| Parameter | Values |
| --- | --- |
| 1px | 0.00 to 50.00, default 1.00 |
| 2px | 0.00 to 50.00, default 1.50 |
| 4px | 0.00 to 50.00, default 1.30 |
| 8px | 0.00 to 50.00, default 1.00 |
| 16px | 0.00 to 50.00, default 1.00 |
| 32px | 0.00 to 50.00, default 1.00 |
| noise | 0.0 to 5.0, default 3.0 |

## DECONVOLUTION

Reverses the blur of air and optics, for linear data (Richardson-Lucy).

- Console name: `deconvolution`
- In: image, mask (optional, where the node works)
- Out: image, with the channels of its input
- Search words: sharpen restore psf

| Parameter | Values |
| --- | --- |
| fwhm | 1.00 to 12.00, default 3.00 |
| iterations | 1 to 50, default 10 |
| protect | 0.0 to 10.0, default 2.0 |
| deringing | 0.00 to 1.00, default 1.00 |

## GLOW

Lets bright parts shine into their surroundings.

- Console name: `glow`
- In: image, mask (optional, where the node works)
- Out: image, with the channels of its input
- Search words: bloom orton halation soft

| Parameter | Values |
| --- | --- |
| radius | 1 to 200, default 30 |
| amount | 0.00 to 2.00, default 0.40 |
| above | 0.00 to 1.00, default 0.50 |
| mode | Screen / Add / Soft light; default screen |

## CONVOLVE

Adds up the pixels around each one with weights that you type: rows apart by ; (up to 15 × 15).

- Console name: `convolve`
- In: image, mask (optional, where the node works)
- Out: image, with the channels of its input
- Search words: kernel custom matrix filter emboss edge

| Parameter | Values |
| --- | --- |
| kernel | a square of numbers, rows apart by `;`; default `0 -1 0; -1 5 -1; 0 -1 0` |
| divide | By sum / No; default by sum |

## NORMAL MAP

Takes brightness as height and makes the normals of that surface, x y z as red green blue (0.5 is level). Feed it into RELIGHT. Scale smooths the height first, so that larger shapes count.

- Console name: `normal_map`
- In: image, mask (optional, where the node works)
- Out: image, RGB
- Search words: bump emboss relief height surface shading light

| Parameter | Values |
| --- | --- |
| strength | 0.0 to 1000.0, default 20.0 |
| scale | 0.0 to 50.0, default 2.0 |
| invert | Off / On; default off |

## PIXELATE

Makes the image out of square blocks of a size, each the mean of its pixels, and keeps its size. Levels above 1 also cut each channel to that many steps, for a small palette.

- Console name: `pixelate`
- In: image, mask (optional, where the node works)
- Out: image, with the channels of its input
- Search words: mosaic blocks minecraft pixel art retro posterize

| Parameter | Values |
| --- | --- |
| size | 2 to 512, default 16 |
| levels | 0 to 32, default 0 |

## SYNTHETIC STARS

Draws a round star (Moffat profile) with the light of each star that Star Detect found, as a mono layer. Put it over a starless image with Layer Merge, mode Screen or Add.

- Console name: `synthetic_stars`
- In: stars (from Star Detect)
- Out: image, mono
- Search words: stars replace round reduce moffat recompose star layer

| Parameter | Values |
| --- | --- |
| fwhm | 1.00 to 10.00, default 2.50 |
| beta | 1.5 to 6.0, default 3.0 |
| brightness | 0.00 to 4.00, default 1.00 |
| count | 1 to 5000, default 2000 |

## DIFFRACTION SPIKES

Draws rays from the brightest stars that Star Detect found, as a mono layer. Put it over the image with Layer Merge, mode Screen or Add.

- Console name: `diffraction_spikes`
- In: stars (from Star Detect)
- Out: image, mono
- Search words: rays vanes newtonian stars flare

| Parameter | Values |
| --- | --- |
| count | 1 to 500, default 40 |
| length | 5 to 600, default 120 |
| width | 0.50 to 4.00, default 1.00 |
| strength | 0.00 to 2.00, default 0.50 |
| angle | -90.0 to 90.0, default 45.0 |
| rays | 4 / 6 / 8 / 2; default 4 |
