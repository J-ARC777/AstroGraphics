# STRETCH

[All nodes](README.md)

## MASKED STRETCH

Stretches linear data in many small steps. Each step is held back where the image is already bright, so star cores and bright nebulae keep their color and shape while the sky comes up to the target. Clip takes that much off the sky first. It measures the image by itself.

- Console name: `masked_stretch`
- In: image, mask (optional, where the node works)
- Out: image, with the channels of its input
- Search words: linear stretch nonlinear stars protect auto

| Parameter | Values |
| --- | --- |
| target | 0.050 to 0.500, default 0.200 |
| steps | 2 to 100, default 30 |
| clip | 0.000 to 0.500, default 0.000 |

## MTF STRETCH

Brightens faint data with a midtones curve between a black and a white point.

- Console name: `mtf_stretch`
- In: image, mask (optional, where the node works)
- Out: image, with the channels of its input
- Search words: histogram transfer levels midtones linear

| Parameter | Values |
| --- | --- |
| shadows | 0.0000 to 1.0000, default 0.0000 |
| midtones | 0.0001 to 0.9999, default 0.5000 |
| highlights | 0.0000 to 1.0000, default 1.0000 |

## GHS STRETCH

Adds contrast around one brightness and protects the shadows and highlights.

- Console name: `ghs_stretch`
- In: image, mask (optional, where the node works)
- Out: image, with the channels of its input
- Search words: generalized hyperbolic linear contrast

| Parameter | Values |
| --- | --- |
| stretch | 0.00 to 10.00, default 0.00 |
| focus | -5.00 to 15.00, default 0.00 |
| symmetry | 0.0000 to 1.0000, default 0.0000 |
| shadows | 0.0000 to 1.0000, default 0.0000 |
| highlights | 0.0000 to 1.0000, default 1.0000 |
| color | Per channel / Keep color; default per channel |

## ASINH STRETCH

Brightens faint data strongly and keeps star colors.

- Console name: `asinh_stretch`
- In: image, mask (optional, where the node works)
- Out: image, with the channels of its input
- Search words: arcsinh linear color

| Parameter | Values |
| --- | --- |
| stretch | 0.00 to 10.00, default 0.00 |
| black | 0.0000 to 0.2000, default 0.0000 |
| color | Keep color / Per channel; default keep color |
