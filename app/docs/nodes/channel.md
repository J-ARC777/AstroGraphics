# CHANNEL

[All nodes](README.md)

## CONSTANT

One color everywhere, at the size of its input, as a plate to blend over or a mask of one value. A mono input gives a mono image of the red value.

- Console name: `constant`
- In: image, mask (optional, where the node works)
- Out: image, with the channels of its input
- Search words: solid fill color plate flat value

| Parameter | Values |
| --- | --- |
| red | 0.000 to 1.000, default 0.500 |
| green | 0.000 to 1.000, default 0.500 |
| blue | 0.000 to 1.000, default 0.500 |

## LAYER MERGE

Stacks layers on a base image: B lies over A, C over both. Each row has a blend mode, opacity and mask. Color takes the color of the layer and the brightness of what is below it.

- Console name: `layer_merge`
- In: image, one image and mask more for each row
- Out: image, with as many channels as its widest input
- The parameters repeat for every row; ADD ROW adds one.
- Search words: layer blend merge composite screen add multiply layers

| Parameter | Values |
| --- | --- |
| mode | Normal / Add / Subtract / Multiply / Screen / Overlay / Lighten / Darken / Difference / Color; default normal |
| opacity | 0.00 to 1.00, default 1.00 |

## CHANNEL EXTRACT

One channel comes out as a mono image, which can be a mask. Several stay in their colors.

- Console name: `channel_extract`
- In: image
- Out: image, with channels as its parameters say
- Search words: extract split separate channel to mask

| Parameter | Values |
| --- | --- |
| red | Off / On; default on |
| green | Off / On; default off |
| blue | Off / On; default off |

## RGB TO LUMINANCE

Makes a mono image from the brightness of a color image, with the weights you choose.

- Console name: `rgb_to_luminance`
- In: image
- Out: image, mono
- Search words: luma grey gray average mono convert maximum

| Parameter | Values |
| --- | --- |
| type | Luminance Weighted / Average / Custom / Maximum; default luminance weighted |
| red | -2.0000 to 2.0000, default 0.2126 |
| green | -2.0000 to 2.0000, default 0.7152 |
| blue | -2.0000 to 2.0000, default 0.0722 |

## CHANNEL BIND

Makes a color image from three mono images: red, green, blue.

- Console name: `channel_bind`
- In: image, image, image
- Out: image, RGB
- Search words: combine rgb merge channels narrowband sho hoo

## SWIZZLE

Chooses for red, green and blue which channel each one takes.

- Console name: `swizzle`
- In: image, mask (optional, where the node works)
- Out: image, RGB
- Search words: swap shuffle reorder channels rgb bgr

| Parameter | Values |
| --- | --- |
| red | Red / Green / Blue / Luminance / Zero / One; default red |
| green | Red / Green / Blue / Luminance / Zero / One; default green |
| blue | Red / Green / Blue / Luminance / Zero / One; default blue |

## CHANNEL MIXER

Makes each channel from a mix of all three. Weights go from 0 to 1, so that no channel turns negative.

- Console name: `channel_mixer`
- In: image, mask (optional, where the node works)
- Out: image, with the channels of its input
- Works on colors: a mono image goes through unchanged.
- Search words: matrix weights

| Parameter | Values |
| --- | --- |
| red_r | 0.000 to 1.000, default 1.000 |
| red_g | 0.000 to 1.000, default 0.000 |
| red_b | 0.000 to 1.000, default 0.000 |
| green_r | 0.000 to 1.000, default 0.000 |
| green_g | 0.000 to 1.000, default 1.000 |
| green_b | 0.000 to 1.000, default 0.000 |
| blue_r | 0.000 to 1.000, default 0.000 |
| blue_g | 0.000 to 1.000, default 0.000 |
| blue_b | 0.000 to 1.000, default 1.000 |

## LUMINANCE INSERT

Gives the first image the brightness of the second and keeps its colors.

- Console name: `luminance_insert`
- In: image, mask (optional, where the node works), image
- Out: image, with the channels of its input
- Search words: lrgb combine

| Parameter | Values |
| --- | --- |
| colors | Ratio / Offset; default ratio |
