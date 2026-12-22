# ADJUST

[All nodes](README.md)

## EXPOSURE

Brightens or darkens in stops, shifts the black level, and sets gamma.

- Console name: `exposure`
- In: image, mask (optional, where the node works)
- Out: image, with the channels of its input
- Search words: gain brightness levels

| Parameter | Values |
| --- | --- |
| exposure | -5.00 to 5.00, default 0.00 |
| offset | -0.2500 to 0.2500, default 0.0000 |
| gamma | 0.25 to 4.00, default 1.00 |

## CURVES

Maps values through smooth curves: one for all channels, then one for each.

- Console name: `curves`
- In: image, mask (optional, where the node works)
- Out: image, with the channels of its input
- Search words: contrast tone levels

| Parameter | Values |
| --- | --- |
| rgb | a curve: points x,y from 0 to 1 |
| red | a curve: points x,y from 0 to 1 |
| green | a curve: points x,y from 0 to 1 |
| blue | a curve: points x,y from 0 to 1 |

## PIXEL MATH

Computes each pixel from a formula that can read up to three images.

- Console name: `pixel_math`
- In: image, mask (optional, where the node works), image, image
- Out: image, with the channels of its input
- Search words: expression formula combine channels mask

| Parameter | Values |
| --- | --- |
| expression | an expression |

## LEVELS

Sets black, white and middle brightness, and the range to put out, for all channels and for each.

- Console name: `levels`
- In: image, mask (optional, where the node works)
- Out: image, with the channels of its input
- Search words: histogram gamma contrast channel cast

| Parameter | Values |
| --- | --- |
| black | 0.0000 to 1.0000, default 0.0000 |
| gamma | 0.25 to 4.00, default 1.00 |
| white | 0.0000 to 1.0000, default 1.0000 |
| out_black | 0.000 to 1.000, default 0.000 |
| out_white | 0.000 to 1.000, default 1.000 |
| red_black | 0.0000 to 1.0000, default 0.0000 |
| red_gamma | 0.25 to 4.00, default 1.00 |
| red_white | 0.0000 to 1.0000, default 1.0000 |
| red_out_black | 0.000 to 1.000, default 0.000 |
| red_out_white | 0.000 to 1.000, default 1.000 |
| green_black | 0.0000 to 1.0000, default 0.0000 |
| green_gamma | 0.25 to 4.00, default 1.00 |
| green_white | 0.0000 to 1.0000, default 1.0000 |
| green_out_black | 0.000 to 1.000, default 0.000 |
| green_out_white | 0.000 to 1.000, default 1.000 |
| blue_black | 0.0000 to 1.0000, default 0.0000 |
| blue_gamma | 0.25 to 4.00, default 1.00 |
| blue_white | 0.0000 to 1.0000, default 1.0000 |
| blue_out_black | 0.000 to 1.000, default 0.000 |
| blue_out_white | 0.000 to 1.000, default 1.000 |

## SHADOWS HIGHLIGHTS

Lifts shadows and holds back highlights, and keeps local contrast.

- Console name: `shadows_highlights`
- In: image, mask (optional, where the node works)
- Out: image, with the channels of its input
- Search words: recover fill light tone

| Parameter | Values |
| --- | --- |
| shadows | -1.00 to 1.00, default 0.30 |
| highlights | -1.00 to 1.00, default 0.30 |
| radius | 1 to 200, default 40 |

## LOCAL CONTRAST

Strengthens or softens structures of about this size.

- Console name: `local_contrast`
- In: image, mask (optional, where the node works)
- Out: image, with the channels of its input
- Search words: clarity texture detail

| Parameter | Values |
| --- | --- |
| amount | -1.00 to 2.00, default 0.50 |
| radius | 1 to 200, default 30 |
| midtones | On / Off; default on |

## CLAHE

Spreads out the brightness of each part of the image by itself, with a limit on how much contrast it adds (contrast limited adaptive histogram equalization).

- Console name: `clahe`
- In: image, mask (optional, where the node works)
- Out: image, with the channels of its input
- Search words: local histogram equalization equalize contrast adaptive

| Parameter | Values |
| --- | --- |
| amount | 0.00 to 1.00, default 0.50 |
| tiles | 2 to 16, default 8 |
| limit | 1.0 to 8.0, default 2.5 |

## HDR MULTISCALE

Brings bright areas larger than the radius down, such as the core of a nebula, and keeps the detail in them. Below the pivot nothing changes.

- Console name: `hdr_multiscale`
- In: image, mask (optional, where the node works)
- Out: image, with the channels of its input
- Search words: dynamic range compress tone mapping core high dynamic

| Parameter | Values |
| --- | --- |
| compress | 0.00 to 1.00, default 0.50 |
| radius | 4 to 300, default 60 |
| pivot | 0.01 to 1.00, default 0.25 |

## DEHAZE

Takes off a veil of light: what even the darkest places nearby have. White stays white.

- Console name: `dehaze`
- In: image, mask (optional, where the node works)
- Out: image, with the channels of its input
- Search words: haze veil fog glow clarity contrast

| Parameter | Values |
| --- | --- |
| amount | 0.00 to 1.00, default 0.50 |
| radius | 2 to 200, default 30 |

## WHITE BALANCE

Makes the image warmer or cooler, and corrects green or magenta casts.

- Console name: `white_balance`
- In: image, mask (optional, where the node works)
- Out: image, with the channels of its input
- Works on colors: a mono image goes through unchanged.
- Search words: temperature tint color cast

| Parameter | Values |
| --- | --- |
| temperature | -100.0 to 100.0, default 0.0 |
| tint | -100.0 to 100.0, default 0.0 |
| red | 0.250 to 3.000, default 1.000 |
| green | 0.250 to 3.000, default 1.000 |
| blue | 0.250 to 3.000, default 1.000 |

## SATURATION

Makes colors stronger or weaker. Vibrance works most on the weak ones.

- Console name: `saturation`
- In: image, mask (optional, where the node works)
- Out: image, with the channels of its input
- Works on colors: a mono image goes through unchanged.
- Search words: vibrance color vivid

| Parameter | Values |
| --- | --- |
| saturation | 0.00 to 3.00, default 1.00 |
| vibrance | -1.00 to 1.00, default 0.00 |

## HSL

Changes hue, saturation and lightness, of all colors or of one group of them.

- Console name: `hsl`
- In: image, mask (optional, where the node works)
- Out: image, with the channels of its input
- Search words: hue saturation lightness color selective region red green blue

| Parameter | Values |
| --- | --- |
| hue | -180.0 to 180.0, default 0.0 |
| saturation | -1.00 to 1.00, default 0.00 |
| lightness | -1.50 to 1.50, default 0.00 |
| red_hue | -45.0 to 45.0, default 0.0 |
| red_saturation | -1.00 to 1.00, default 0.00 |
| red_lightness | -1.50 to 1.50, default 0.00 |
| red_fade_in | 0.0 to 360.0, default 326.0 |
| red_start | 0.0 to 360.0, default 349.0 |
| red_end | 0.0 to 360.0, default 7.5 |
| red_fade_out | 0.0 to 360.0, default 22.5 |
| orange_hue | -45.0 to 45.0, default 0.0 |
| orange_saturation | -1.00 to 1.00, default 0.00 |
| orange_lightness | -1.50 to 1.50, default 0.00 |
| orange_fade_in | 0.0 to 360.0, default 7.5 |
| orange_start | 0.0 to 360.0, default 22.5 |
| orange_end | 0.0 to 360.0, default 37.5 |
| orange_fade_out | 0.0 to 360.0, default 52.5 |
| yellow_hue | -45.0 to 45.0, default 0.0 |
| yellow_saturation | -1.00 to 1.00, default 0.00 |
| yellow_lightness | -1.50 to 1.50, default 0.00 |
| yellow_fade_in | 0.0 to 360.0, default 37.5 |
| yellow_start | 0.0 to 360.0, default 52.5 |
| yellow_end | 0.0 to 360.0, default 75.0 |
| yellow_fade_out | 0.0 to 360.0, default 105.0 |
| green_hue | -45.0 to 45.0, default 0.0 |
| green_saturation | -1.00 to 1.00, default 0.00 |
| green_lightness | -1.50 to 1.50, default 0.00 |
| green_fade_in | 0.0 to 360.0, default 75.0 |
| green_start | 0.0 to 360.0, default 105.0 |
| green_end | 0.0 to 360.0, default 135.0 |
| green_fade_out | 0.0 to 360.0, default 165.0 |
| aqua_hue | -45.0 to 45.0, default 0.0 |
| aqua_saturation | -1.00 to 1.00, default 0.00 |
| aqua_lightness | -1.50 to 1.50, default 0.00 |
| aqua_fade_in | 0.0 to 360.0, default 135.0 |
| aqua_start | 0.0 to 360.0, default 165.0 |
| aqua_end | 0.0 to 360.0, default 195.0 |
| aqua_fade_out | 0.0 to 360.0, default 225.0 |
| blue_hue | -45.0 to 45.0, default 0.0 |
| blue_saturation | -1.00 to 1.00, default 0.00 |
| blue_lightness | -1.50 to 1.50, default 0.00 |
| blue_fade_in | 0.0 to 360.0, default 195.0 |
| blue_start | 0.0 to 360.0, default 225.0 |
| blue_end | 0.0 to 360.0, default 247.5 |
| blue_fade_out | 0.0 to 360.0, default 262.5 |
| purple_hue | -45.0 to 45.0, default 0.0 |
| purple_saturation | -1.00 to 1.00, default 0.00 |
| purple_lightness | -1.50 to 1.50, default 0.00 |
| purple_fade_in | 0.0 to 360.0, default 247.5 |
| purple_start | 0.0 to 360.0, default 262.5 |
| purple_end | 0.0 to 360.0, default 281.0 |
| purple_fade_out | 0.0 to 360.0, default 304.0 |
| magenta_hue | -45.0 to 45.0, default 0.0 |
| magenta_saturation | -1.00 to 1.00, default 0.00 |
| magenta_lightness | -1.50 to 1.50, default 0.00 |
| magenta_fade_in | 0.0 to 360.0, default 281.0 |
| magenta_start | 0.0 to 360.0, default 304.0 |
| magenta_end | 0.0 to 360.0, default 326.0 |
| magenta_fade_out | 0.0 to 360.0, default 349.0 |

## HUE CURVES

Changes hue, saturation and lightness of single colors with curves over the hue.

- Console name: `hue_curves`
- In: image, mask (optional, where the node works)
- Out: image, with the channels of its input
- Works on colors: a mono image goes through unchanged.
- Search words: selective color hsl

| Parameter | Values |
| --- | --- |
| hue | a curve over the hue circle |
| saturation | a curve over the hue circle |
| lightness | a curve over the hue circle |

## COLOR BALANCE

Colors shadows, midtones and highlights with one wheel each.

- Console name: `color_balance`
- In: image, mask (optional, where the node works)
- Out: image, with the channels of its input
- Works on colors: a mono image goes through unchanged.
- Search words: lift gamma gain wheels grade

| Parameter | Values |
| --- | --- |
| lift_r | -0.250 to 0.250, default 0.000 |
| lift_g | -0.250 to 0.250, default 0.000 |
| lift_b | -0.250 to 0.250, default 0.000 |
| gamma_r | 0.330 to 3.000, default 1.000 |
| gamma_g | 0.330 to 3.000, default 1.000 |
| gamma_b | 0.330 to 3.000, default 1.000 |
| gain_r | 0.250 to 3.000, default 1.000 |
| gain_g | 0.250 to 3.000, default 1.000 |
| gain_b | 0.250 to 3.000, default 1.000 |

## SCNR

Subtractive Chromatic Noise Reduction: removes a green or magenta cast.

- Console name: `scnr`
- In: image, mask (optional, where the node works)
- Out: image, with the channels of its input
- Works on colors: a mono image goes through unchanged.
- Search words: remove green cast unpurple magenta noise

| Parameter | Values |
| --- | --- |
| amount | 0.00 to 1.00, default 1.00 |
| color | Green / Magenta; default green |
| limit | Average / Maximum; default average |
| brightness | Keep / Change; default keep |

## SELECTIVE COLOR

Adds or takes away cyan, magenta, yellow and black in one group of colors at a time: reds to magentas, and whites, neutrals and blacks. The other colors stay.

- Console name: `selective_color`
- In: image, mask (optional, where the node works)
- Out: image, with the channels of its input
- Works on colors: a mono image goes through unchanged.
- Search words: cmyk color range print correct

| Parameter | Values |
| --- | --- |
| reds_cyan | -1.00 to 1.00, default 0.00 |
| reds_magenta | -1.00 to 1.00, default 0.00 |
| reds_yellow | -1.00 to 1.00, default 0.00 |
| reds_black | -1.00 to 1.00, default 0.00 |
| yellows_cyan | -1.00 to 1.00, default 0.00 |
| yellows_magenta | -1.00 to 1.00, default 0.00 |
| yellows_yellow | -1.00 to 1.00, default 0.00 |
| yellows_black | -1.00 to 1.00, default 0.00 |
| greens_cyan | -1.00 to 1.00, default 0.00 |
| greens_magenta | -1.00 to 1.00, default 0.00 |
| greens_yellow | -1.00 to 1.00, default 0.00 |
| greens_black | -1.00 to 1.00, default 0.00 |
| cyans_cyan | -1.00 to 1.00, default 0.00 |
| cyans_magenta | -1.00 to 1.00, default 0.00 |
| cyans_yellow | -1.00 to 1.00, default 0.00 |
| cyans_black | -1.00 to 1.00, default 0.00 |
| blues_cyan | -1.00 to 1.00, default 0.00 |
| blues_magenta | -1.00 to 1.00, default 0.00 |
| blues_yellow | -1.00 to 1.00, default 0.00 |
| blues_black | -1.00 to 1.00, default 0.00 |
| magentas_cyan | -1.00 to 1.00, default 0.00 |
| magentas_magenta | -1.00 to 1.00, default 0.00 |
| magentas_yellow | -1.00 to 1.00, default 0.00 |
| magentas_black | -1.00 to 1.00, default 0.00 |
| whites_cyan | -1.00 to 1.00, default 0.00 |
| whites_magenta | -1.00 to 1.00, default 0.00 |
| whites_yellow | -1.00 to 1.00, default 0.00 |
| whites_black | -1.00 to 1.00, default 0.00 |
| neutrals_cyan | -1.00 to 1.00, default 0.00 |
| neutrals_magenta | -1.00 to 1.00, default 0.00 |
| neutrals_yellow | -1.00 to 1.00, default 0.00 |
| neutrals_black | -1.00 to 1.00, default 0.00 |
| blacks_cyan | -1.00 to 1.00, default 0.00 |
| blacks_magenta | -1.00 to 1.00, default 0.00 |
| blacks_yellow | -1.00 to 1.00, default 0.00 |
| blacks_black | -1.00 to 1.00, default 0.00 |

## UNPURPLE

Takes the purple or blue halos off bright stars, which lenses make. It works only around small bright spots no wider than star size, out to the radius, and leaves the rest of the image alone, unlike SCNR.

- Console name: `unpurple`
- In: image, mask (optional, where the node works)
- Out: image, with the channels of its input
- Works on colors: a mono image goes through unchanged.
- Search words: fringe halo chromatic aberration purple blue stars lens

| Parameter | Values |
| --- | --- |
| amount | 0.00 to 1.00, default 1.00 |
| radius | 1 to 50, default 8 |
| threshold | 0.000 to 0.500, default 0.050 |
| star_size | 1 to 20, default 4 |

## CALIBRATE

Takes a master dark off a light frame and divides it by a master flat, for one image; stacking is not part of it. The dark should hold the bias, or use a master bias in its place. Flat level is the mean of the flat, so that the light keeps its brightness: view the flat and the STATISTICS panel (F7) shows it. Either input may be left open. Use it on linear data, before Debayer's colors are judged.

- Console name: `calibrate`
- In: image, mask (optional, where the node works), image, image
- Out: image, with the channels of its input
- Search words: dark flat bias master preprocess light frame

| Parameter | Values |
| --- | --- |
| dark_scale | 0.000 to 2.000, default 1.000 |
| flat_level | 0.010 to 1.000, default 0.500 |

## BLACK AND WHITE

Turns color into grey, with a weight for each channel.

- Console name: `black_and_white`
- In: image, mask (optional, where the node works)
- Out: image, with the channels of its input
- Works on colors: a mono image goes through unchanged.
- Search words: monochrome grey desaturate

| Parameter | Values |
| --- | --- |
| red | -2.000 to 2.000, default 0.213 |
| green | -2.000 to 2.000, default 0.715 |
| blue | -2.000 to 2.000, default 0.072 |

## INVERT

Turns the image into its negative.

- Console name: `invert`
- In: image, mask (optional, where the node works)
- Out: image, with the channels of its input
- Search words: negative

## GRADIENT MAP

Colors the image by its brightness, from the shadow color to the highlight color. Brightness stays. The colors mix straight, so opposite hues meet in grey.

- Console name: `gradient_map`
- In: image, mask (optional, where the node works)
- Out: image, RGB
- Search words: tone split toning colorize duotone false color

| Parameter | Values |
| --- | --- |
| shadow_hue | 0 to 360, default 220 |
| shadow_sat | 0.00 to 1.00, default 0.60 |
| light_hue | 0 to 360, default 35 |
| light_sat | 0.00 to 1.00, default 0.60 |
| balance | 0.05 to 0.95, default 0.50 |
| amount | 0.00 to 1.00, default 1.00 |

## LUT

Changes colors as a lookup table in a .cube file says, 1D or 3D, such as a film look.

- Console name: `lut`
- In: image, mask (optional, where the node works)
- Out: image, with the channels of its input
- Search words: cube lookup table look film grade color

| Parameter | Values |
| --- | --- |
| file | a file to read |
| strength | 0.00 to 1.00, default 1.00 |

## BACKGROUND EXTRACT

Fits a smooth sky to dark places in the image and takes it off.

- Console name: `background_extract`
- In: image, mask (optional, where the node works)
- Out: image, with the channels of its input
- Search words: gradient removal light pollution dbe abe flatten

| Parameter | Values |
| --- | --- |
| model | Polynomial / Spline; default polynomial |
| degree | 1 to 5, default 2 |
| samples | 6 to 40, default 20 |
| tolerance | 0.5 to 5.0, default 2.0 |
| smoothing | 0.00 to 1.00, default 0.30 |
| correction | Subtract / Divide; default subtract |
| show | Corrected / Background; default corrected |

## BACKGROUND NEUTRAL

Makes the sky grey by shifting the channels to one level.

- Console name: `background_neutral`
- In: image, mask (optional, where the node works)
- Out: image, with the channels of its input
- Works on colors: a mono image goes through unchanged.
- Search words: neutralize color cast

| Parameter | Values |
| --- | --- |
| level | Average / Darkest; default average |

## VIGNETTE

Darkens or brightens the edges, also to correct a lens. The center may lie outside the image, and size and softness reach past the corners, for a slight or lopsided falloff. Roundness 1 is a circle, 0 the shape of the image; angle turns the oval.

- Console name: `vignette`
- In: image, mask (optional, where the node works)
- Out: image, with the channels of its input
- Search words: falloff edges finish

| Parameter | Values |
| --- | --- |
| amount | -1.50 to 1.50, default -0.50 |
| size | 0.00 to 3.00, default 0.50 |
| softness | 0.01 to 3.00, default 0.60 |
| x | -0.500 to 1.500, default 0.500 |
| y | -0.500 to 1.500, default 0.500 |
| roundness | 0.00 to 1.00, default 1.00 |
| angle | -90 to 90, default 0 |

## LENS PROFILE

Corrects barrel and pincushion distortion with the numbers of a lens profile (k1, k2), counted from the middle to the corner. Zoom fills the edges.

- Console name: `lens_profile`
- In: image, mask (optional, where the node works)
- Out: image, with the channels of its input
- Search words: distortion barrel pincushion lens correction geometry

| Parameter | Values |
| --- | --- |
| k1 … k2 | -0.500 to 0.500, default 0.000 |
| zoom | 0.500 to 1.500, default 1.000 |

## CHROMATIC ABERRATION

Moves red and blue towards or away from the middle, so that colored fringes at the edges meet. The numbers are pixels at the corners.

- Console name: `chromatic_aberration`
- In: image, mask (optional, where the node works)
- Out: image, with the channels of its input
- Works on colors: a mono image goes through unchanged.
- Search words: fringe lateral color lens correction purple

| Parameter | Values |
| --- | --- |
| red | -5.00 to 5.00, default 0.00 |
| blue | -5.00 to 5.00, default 0.00 |

## RETOUCH

Covers spots, such as dust, a satellite trail or a hot pixel, with pixels from another place. While it is selected, click the image to place a spot, drag to paint a row of them, drag a ring to move it, right-click a ring to remove it and Shift+wheel to size it. Heal takes only the detail from there.

- Console name: `retouch`
- In: image, mask (optional, where the node works)
- Out: image, with the channels of its input
- Search words: clone heal stamp spot dust satellite trail remove repair

| Parameter | Values |
| --- | --- |
| mode | Heal / Clone; default heal |
| radius | 2 to 200, default 20 |
| feather | 0.00 to 1.00, default 0.50 |
| spots | 0 to 40, default 0 |
| x1 … x40 | 0.0000 to 1.0000, default 0.5000 |
| y1 … y40 | 0.0000 to 1.0000, default 0.5000 |
| from_x1 … from_x40 | 0.0000 to 1.0000, default 0.6000 |
| from_y1 … from_y40 | 0.0000 to 1.0000, default 0.5000 |
| size1 … size40 | 0 to 200, default 0 |

## BIT DEPTH

Converts to 8, 16 or 32 bits, to write deep images to files of fewer bits. More bits than the input has add no detail. 8 and 16 cut off below 0 and above 1. 32 keeps everything.

- Console name: `bit_depth`
- In: image
- Out: image, with the channels of its input
- Search words: convert quantize dither 8 16 32

| Parameter | Values |
| --- | --- |
| depth | 8 / 16 / 32; default 16 |
| dither | Off / On; default off |

## THRESHOLD

Leaves only a few steps of brightness. With one bit, what is above the threshold is white.

- Console name: `threshold`
- In: image
- Out: image, with the channels of its input
- Search words: posterize quantize binarize steps dither

| Parameter | Values |
| --- | --- |
| bits | 1 to 16, default 1 |
| dither | Off / On; default off |
| threshold | 0.0000 to 1.0000, default 0.5000 |

## RELIGHT

Lights the image from a direction, over the surface of a normal map (from NORMAL MAP). Level places keep their brightness; slopes toward the light get brighter. Shade also darkens the slopes away from it.

- Console name: `relight`
- In: image, mask (optional, where the node works), image
- Out: image, with the channels of its input
- Search words: light shading relief bump normal lamp direction specular

| Parameter | Values |
| --- | --- |
| azimuth | 0 to 360, default 315 |
| elevation | 5 to 90, default 45 |
| intensity | 0.00 to 4.00, default 1.00 |
| ambient | 0.00 to 1.00, default 0.00 |
| red | 0.000 to 1.000, default 1.000 |
| green | 0.000 to 1.000, default 1.000 |
| blue | 0.000 to 1.000, default 1.000 |
| specular | 0.00 to 2.00, default 0.00 |
| shininess | 1 to 200, default 32 |
| mode | Shade / Light; default shade |
