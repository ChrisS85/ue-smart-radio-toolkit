<!-- README.md - the package Kitchen Timer for the UE Smart Radio Toolkit: how it is used, what is in it, how to make your own app from it -->
# Kitchen Timer 1.0.0

A countdown of up to 23 hours 59 minutes, with music. At the end a bell rings or a melody plays.

This is also an example app. It shows how to build a package for the UE Smart Radio Toolkit.

## Install and use

- Requires the UE Smart Radio Toolkit 1.1.80 or newer and the Apps package 1.0.21 or newer on the radio.
- Install: copy the zip file into the Toolkit's packages folder and select it on the card "3rd party packages".
- On the radio: Home > Kitchen Timer. Set the hours and minutes with "Set Time", then select "Start Timer".
- Music: none, Groove Salad or one of the preset buttons. It stops at the end.
- Sound: Bell or Melody, for 1 minute or until a button is pressed.
- A station that is playing continues under the bell. The melody stops it. At volume 0 the bell rings instead of the melody.
- Also rings when the radio is switched off.

## What is in the package

```
kitchen-timer-1.0.0
    package.ini                    name, version and author, as the Toolkit shows them
    README.md                      this file, stays in the zip
    LICENSE                        stays in the zip
    KitchenTimer                   the app, copied to the radio
        KitchenTimerMeta.lua       runs when the radio starts: adds the row to the Home menu, sets the first settings
        KitchenTimerApplet.lua     the app itself, loaded when the row is opened
        melody.mp3                 the melody
```

## Make your own app from it

This example makes an app called Egg Timer.

1. Copy the folder `kitchen-timer-1.0.0` and name the copy `egg-timer-1.0.0`.
2. Rename the folder `KitchenTimer` to `EggTimer`, and the two Lua files to `EggTimerMeta.lua` and `EggTimerApplet.lua`.
   The files must begin with the exact name of the folder.
3. In both Lua files, replace `KitchenTimer` with `EggTimer` and `Kitchen Timer` with `Egg Timer`.
4. In `package.ini`, write `name = Egg Timer`, `version = 1.0.0` and your own name as `author`.
5. Change the app. The table below shows where things are.
6. Check it: `python check_package.py egg-timer-1.0.0`. It prints `PASS`, or what to change.
7. Zip the folder `egg-timer-1.0.0` and install it with the Toolkit.

For the next version, raise `version` in `package.ini` and make the zip again. Keep the folder name and the author. The
Toolkit then installs it as an update.

`check_package.py` and all the rules are in
[making-apps](https://github.com/HieronymusFox/ue-smart-radio-toolkit/tree/main/making-apps).

## Where things are in KitchenTimerApplet.lua

| To change | Look at |
|---|---|
| The station that plays during the countdown | `STATION`, near the top |
| The melody | Replace `melody.mp3`. At most 3 MB. |
| The list with its rows | `show`, `updateRows` |
| The screen for hours and minutes | `chooseTime` |
| The choice of music, with the radio's presets | `chooseMusic`, `playMusic` |
| The choice of bell or melody | `chooseSound` |
| The countdown, also while the app is closed | `startTimer`, `showCountdown` |
| What happens at the end | `ring` |
| Keeping a radio on battery from switching itself off | `stayOn` |
