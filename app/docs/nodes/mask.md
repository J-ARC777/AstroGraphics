# MASK

[All nodes](README.md)

## LUMINANCE MASK

Selects a range of brightness.

- Console name: `luminance_mask`
- In: image
- Out: mask, mono
- Search words: lum range luma luminosity threshold highlights shadows

| Parameter | Values |
| --- | --- |
| low | 0.0000 to 1.0000, default 0.2000 |
| high | 0.0000 to 1.0000, default 1.0000 |
| softness | 0.0000 to 0.5000, default 0.1000 |
| invert | Off / On; default off |

## STAR MASK

Draws a soft disc on every star that Star Detect found.

- Console name: `star_mask`
- In: stars (from Star Detect)
- Out: mask, mono
- Search words: points

| Parameter | Values |
| --- | --- |
| size | 0.20 to 5.00, default 1.50 |
| softness | 0.00 to 1.00, default 0.50 |

## COMBINE MASK

Adds, intersects or subtracts two masks.

- Console name: `combine_mask`
- In: mask, mask
- Out: mask, mono
- Search words: mask merge combine screen product union

| Parameter | Values |
| --- | --- |
| operation | Add / Intersect / Subtract; default add |
| math | Screen / Min/max; default screen |

## MASK REFINE

Grows or shrinks, feathers, tightens and inverts a mask.

- Console name: `mask_refine`
- In: mask
- Out: mask, mono
- Search words: blur invert dilate erode levels

| Parameter | Values |
| --- | --- |
| grow | -50 to 50, default 0 |
| feather | 0.0 to 100.0, default 0.0 |
| black | 0.00 to 1.00, default 0.00 |
| white | 0.00 to 1.00, default 1.00 |
| invert | Off / On; default off |

## LINEAR GRADIENT

A mask that fades from one point to another.

- Console name: `linear_gradient`
- In: image
- Out: mask, mono
- Search words: graduated ramp

| Parameter | Values |
| --- | --- |
| x1 … x2 | 0.000 to 1.000, default 0.500 |
| y1 … y2 | 0.000 to 1.000, default 0.200 |
| invert | Off / On; default off |

## RADIAL GRADIENT

An oval mask with a soft edge.

- Console name: `radial_gradient`
- In: image
- Out: mask, mono
- Search words: ellipse circle vignette

| Parameter | Values |
| --- | --- |
| x | 0.000 to 1.000, default 0.500 |
| y | 0.000 to 1.000, default 0.500 |
| width | 0.010 to 1.500, default 0.300 |
| height | 0.010 to 1.500, default 0.300 |
| softness | 0.00 to 1.00, default 0.50 |
| invert | Off / On; default off |

## COLOR RANGE

Selects pixels by their hue.

- Console name: `color_range`
- In: image
- Out: mask, mono
- Search words: hue select

| Parameter | Values |
| --- | --- |
| hue | 0 to 360, default 0 |
| width | 1 to 180, default 40 |
| softness | 1 to 180, default 30 |
| saturation | 0.00 to 1.00, default 0.10 |
| invert | Off / On; default off |
