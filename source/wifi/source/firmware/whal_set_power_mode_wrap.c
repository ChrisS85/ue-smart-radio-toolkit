/* whal_set_power_mode_wrap.c - FIXED C for the stock function whal_set_power_mode_wrap: the RAM replacement of hal slot 0x0c8, wakes the MAC interface before the ROM power-mode routine; before the network sleep it makes sure that the 32,768 Hz sleep clock is right (fix F-225) */
/*
 * @replaces whal_set_power_mode_wrap 0x52449c
 * @fix F-225 the chip makes its 32,768 Hz clock from an internal oscillator with the count in LPO_CAL (0x40e0); the
 *            loader switches the measurement of that oscillator on (bit 20) for good. A measurement that is cut off
 *            leaves a broken count (227 or so: the clock at about half speed), which can stay for good with the
 *            measurement on; the chip then wakes at the wrong time and misses the router's beacons (53 wrong clock
 *            steps in 455 sleeps, none in 4,983 with the measurement off). Now, each time mode 4 (network sleep) is asked for and the MAC is still awake:
 *            with the measurement off, the chip's own test counter (0x40e4, 0x40e8) holds the clock against the
 *            26 MHz crystal; when it is right (a little fast is, slow is not) nothing is touched and the count
 *            stays. When it is not, or the measurement is on (the loader's state), the oscillator is measured, the measurement is switched off, and
 *            the count kept must be the one just read and must give a right clock; at most three times, then the
 *            measurement stays on, as the loader left it, until the next sleep. Modes 1 and 2, also with the power
 *            saving off: a broken count (1 to 8,191) is ended by switching the measurement off and on.
 *            Trigger: a call with mode 4 while 0x40cc reads 0, or with mode 1 or 2 while the count in 0x40e0 is
 *            1 to 8,191.
 *
 * Stock:      0x52449c (code view 0x92449c), 50 bytes, text/whal.S
 * What:       mode 1 or 2: MAC_SLEEP_CONTROL (0x3e00 + 0x2cc = 0x40cc) = 0, read back, then spins while
 *             SYSTEM_SLEEP (0x40c4) bit 2 (MAC_IF) is set (no time limit). Mode 4: the clock check above. Then the
 *             ROM routine saved at whal_ram_ctx+44 (mode); its result is returned.
 * Parameters: mode - the power mode.
 * Returns:    the ROM routine's result.
 * Kind:       MMIO and polling loops; an indirect call through the saved pointer.
 */
#include "fw.h"

#define LPO_LEN    FW_REG32(0x3e00 + 0x2d4)     /* the measurement's length in periods of the oscillator; never written while it runs: that can leave a broken count for good */
#define LPO_CAL    FW_REG32(0x3e00 + 0x2e0)     /* bit 20 measure again and again, bits 0..19 the count (read only) */
#define LPO_CTL    FW_REG32(0x3e00 + 0x2e4)     /* bit 5 start, bits 0..4 periods of the 32,768 Hz clock */
#define LPO_TEST   FW_REG32(0x3e00 + 0x2e8)     /* bits 0..15 the 26 MHz cycles counted; bit 16 (ready) stays 0 while LPO_CAL bit 20 is 0 */
#define MAC_CYCLES FW_REG32(0x27e00 + 0x2f8)    /* 44 MHz, runs while the MAC is awake; not made from the 32 kHz */
#define LPO_ON     0x100000
#define TWO        52800                        /* 1.2 ms, more than two whole measurements of 0.56 ms */

/* the 20000 passes only end it should MAC_CYCLES stand still */
static void lpo_wait(u32 cycles)
{
    u32 t = MAC_CYCLES, n = 20000;

    while (MAC_CYCLES - t < cycles && --n != 0)
        ;
}

/* 16 periods of 32,768 Hz are 12,695 cycles of 26 MHz, 0.49 ms; a fresh count gives 12,665..12,690 (180 tests on two radios), a
   broken one 20,000 to 25,500. After 0.7 ms a test at the right speed is over, and one that still runs is past 16,000.
   Right is 12,636..12,700, on purpose not even: a slow clock wakes the chip late, and below -0.2 % it misses beacons (12
   misses in 28 minutes there, 2 in 233 minutes above); a fast one wakes it early */
static u32 lpo_right(void)
{
    u32 v;

    LPO_CTL = 0x20 | 16;
    lpo_wait(30800);
    v = LPO_TEST;
    LPO_CTL = 0;
    return (u16)v - 12636u <= 64;
}

static void lpo_check(void)
{
    u32 n, c;

    /* bit 20 off and a count that can be one */
    if (LPO_CAL - 8192 < LPO_ON - 8192 && lpo_right())
        return;
    if (LPO_LEN == 1057) {          /* the ROM's length for 26 MHz (0x4e1338): 0.09 % slow; two periods more: 0.1 % fast */
        LPO_CAL = 0;
        lpo_wait(TWO);
        LPO_LEN = 1059;
    }
    for (n = 3; n != 0; n--) {
        LPO_CAL = LPO_ON;
        lpo_wait(TWO + n * 4096);   /* another moment of the measurement each time */
        c = LPO_CAL;
        LPO_CAL = 0;                /* can leave a broken count: 23 times in 3,205 */
        lpo_wait(TWO);              /* what is still running ends before the count is looked at */
        if (c - LPO_ON >= 8192 && c - LPO_ON - LPO_CAL + 64 <= 128 && lpo_right())
            return;
    }
    LPO_CAL = LPO_ON;
    lpo_wait(TWO);                  /* not asleep on the last broken count */
}

int whal_set_power_mode_wrap(int mode)
{
    if ((u32)(mode - 1) < 2) {
        FW_REG32(0x3e00 + 0x2cc) = 0;
        (void)FW_REG32(0x3e00 + 0x2cc);
        while (FW_REG32(0x3e00 + 0x2c4) & 4)
            ;
        /* a broken count (never 0: that leaves the clock right, and is what a board with its own 32 kHz clock shows) can
           stay for good, also with the measurement on; off and on again ends it (54 of 54, two radios) */
        if ((LPO_CAL & (LPO_ON - 1)) - 1 < 8191) {
            LPO_CAL = 0;
            LPO_CAL = LPO_ON;
        }
    } else if (mode == 4 && FW_REG32(0x3e00 + 0x2cc) == 0) {
        lpo_check();
    }
    return (*(int (**)())(whal_ram_ctx + 44))(mode);
}
