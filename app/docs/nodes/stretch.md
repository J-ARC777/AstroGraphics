# STRETCH

[All nodes](README.md)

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
