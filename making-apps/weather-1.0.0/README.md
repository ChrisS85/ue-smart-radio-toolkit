<!-- README.md - the package Weather for the UE Smart Radio Toolkit: how it is used, what is in it, how to make your own app from it -->
# Weather 1.0.0

The weather now and the forecast for 7 days, for one location.

This is also an example app. It shows how to build a package for the UE Smart Radio Toolkit.

## Install and use

- Requires the UE Smart Radio Toolkit 1.1.80 or newer and the Apps package 1.0.21 or newer on the radio.
- Install: copy the zip file into the Toolkit's packages folder and select it on the card "3rd party packages".
- On the radio: Home > Settings > Weather. The first time, enter a location with the knob and select it from the list.
- Letters without accents are enough: Zurich, Sao Paulo.
- Units: °F or °C.
- Screensaver, with the clock and date: Settings > Screen > Screensavers.
- Weather data by Open-Meteo.com. Location search: GeoNames

## What is in the package

```
weather-1.0.0
    package.ini               name, version and author, as the Toolkit shows them
    README.md                 this file, stays in the zip
    LICENSE                   stays in the zip
    Weather                   the app, copied to the radio
        WeatherMeta.lua       runs when the radio starts: adds the row and the screensaver, sets the first settings
        WeatherApplet.lua     the app itself, loaded when it is opened
        weather_icon.png      the icon of the row, 41 x 41 pixels
```

## Make your own app from it

This example makes an app called Tides.

1. Copy the folder `weather-1.0.0` and name the copy `tides-1.0.0`.
2. Rename the folder `Weather` to `Tides`, and the two Lua files to `TidesMeta.lua` and `TidesApplet.lua`. The files must
   begin with the exact name of the folder.
3. In both Lua files, replace `Weather` with `Tides`, with the capital letter.
4. In `package.ini`, write `name = Tides`, `version = 1.0.0` and your own name as `author`.
5. Change the app. The table below shows where things are.
6. Check it: `python check_package.py tides-1.0.0`. It prints `PASS`, or what to change.
7. Zip the folder `tides-1.0.0` and install it with the Toolkit.

For the next version, raise `version` in `package.ini` and make the zip again. Keep the folder name and the author. The
Toolkit then installs it as an update.

`check_package.py` and all the rules are in
[making-apps](https://github.com/HieronymusFox/ue-smart-radio-toolkit/tree/main/making-apps).

## Where things are

| To change | Look at |
|---|---|
| The menu that has the row, and its icon | `registerApplet` in `WeatherMeta.lua` |
| The entry in the list of screensavers | `configureApplet` in `WeatherMeta.lua` |
| Reading from the internet | `ask`, `read` in `WeatherApplet.lua` |
| How often it reads | `KEEP_MS`, `PAUSES`, near the top |
| The list with its rows | `show` |
| The forecast screen | `showForecast`, `weatherTexts` |
| The screensaver | `openScreensaver`, `refresh` |
| Entering and choosing a location | `enterLocation`, `chooseLocation` |
| The choice of °F or °C | `chooseUnits` |
