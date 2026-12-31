# state.sh - tells the UE Smart Radio Toolkit which of the package's two kernels the radio has; read-only; the Toolkit sends it to the radio's sh on standard input
#
# It prints only these lines and ends with 0:
#   fits=yes, or fits=no with why=<sentence>   whether the kernels are made for this radio and firmware
#   current=<item>                             the radio runs this kernel of the package
#   current=<name> and update=yes              the radio runs an earlier build of the Modified kernel (earlier_*,
#                                              earlier2_* in VERSION): its name without the package's number, and the
#                                              package holds a newer build
#   current=<item> and update=yes              the radio runs the Original kernel (1.0.9: a firmware update puts it
#                                              back, and the Toolkit's card then says that an update is available)
#   restart=<item or name>                     this kernel is on the kernel volume and is used after the next restart
#                                              (an earlier build of the Modified kernel by the name without the number);
#                                              said whenever the kernel that runs is not the one the volume holds
#   status=<sentence> and add.install=--accept-unknown
#                                              a kernel that is neither of the two: the card's sentence, and the
#                                              argument the Toolkit adds to the install command without asking
#
# The judgment is the Toolkit's (radiolink kernel.rs, state). Where the package's installer has never run (no volume
# named kernel_prev) the kernel volume is not read at all, since one pass over it took 11 s on a radio that was
# playing: the kernel is judged by the build line of the kernel that runs alone (the Modified kernel's three builds,
# or the Original), and restart= is never said. Where kernel_prev exists, or after an install until the restart (1.0.10), as install.sh --state judges: what the
# kernel volume holds (the package's Modified kernel or one of its earlier builds, or the Original kernel), then
# whether the kernel that runs is that one. The volume is read in one pass, as the Toolkit's own reading does
# (kernel.rs, volume_script): the md5 of its first bytes at the Modified kernel's size, then the md5 of the bytes from
# there to the Original kernel's size, through a device node made in the RAM disk and removed at once; nothing else
# is written.
#
# The values in @...@ are written in by build.py from VERSION and package.ini: VERSION is not on the radio during a
# reading. KERNEL_TEST_ROOT is for tests on another computer only: a folder that stands in for the radio's files.
R=${KERNEL_TEST_ROOT:-}
FIRMWARE='9.0.2 r17160'
SIZE=3183648
MD5='ef8572ce9b8f1293cc6e826f3cc1df8a'
UNAME='#2 PREEMPT RT hf Sun Dec 06 22:17 EST 2026'
EARLIER_MD5='90a28deef3ef6cfa9562e4de96def408'
EARLIER_UNAME='#2 PREEMPT RT Mon Nov 30 16:39:29 EST 2026'
EARLIER2_MD5='07b3c53670c7bd138e075381b8c1f28e'
EARLIER2_UNAME='#2 PREEMPT RT Wed Dec 02 22:40:03 EST 2026'
OWN_HEAD_MD5='1fa7e278693b22ca3ea544483bf399e3'
OWN_TAIL_MD5='7e44c9ae49efc6f640b2e6dcabdea181'
OWN_UNAME='#1 PREEMPT RT Tue Nov 3 12:29:36 EST 2026'
OWN_CODE_SIZE=2380354
OWN_CODE_MD5='1a84982452db0d65373cd98974e13d61'
SKIP=777
COUNT=3
FROM=1057
LEN=8184
MOD_NAME='Modified kernel 1.0.10 (2.6.26.8-rt16 hf)'
EARLIER_NAME='Modified kernel (2.6.26.8-rt16 hf)'
ORIG_NAME='Community 9.0.2 kernel (Original)'

if ! grep -q -E 'Hardware[[:space:]]*:[[:space:]]*(Baby|Logitech MX25 Baby Board)' $R/proc/cpuinfo 2>/dev/null; then
	echo "fits=no"
	echo "why=This device is not a UE Smart Radio or Squeezebox Radio."
	exit 0
fi
fw_fits() {
	# firmware $1 ("9.0.2 r17164") is $2 or newer, by its four numbers; 10 and later is the UE Smart Radio's own line
	echo "$1|$2" | awk -F'|' '{
		x = $1; y = $2
		gsub(/[^0-9]+/, " ", x); gsub(/[^0-9]+/, " ", y)
		if (split(x, a, " ") < 4 || split(y, b, " ") < 4 || a[1] + 0 >= 10) exit 1
		for (i = 1; i <= 4; i++) { if (a[i] + 0 > b[i] + 0) exit 0; if (a[i] + 0 < b[i] + 0) exit 1 }
		exit 0
	}'
}
fw=`head -1 $R/etc/squeezeos.version 2>/dev/null`
if ! fw_fits "$fw" "$FIRMWARE"; then
	echo "fits=no"
	echo "why=The kernel package requires Community Firmware $FIRMWARE or newer. Install the required firmware first."
	exit 0
fi
# 1.0.8: NEWER: a firmware newer than the one the kernels were made for. Its own kernel counts as the Original when its
# code is the same; a kernel that is none of these is refused there, as install.sh refuses it
NEWER=
[ "$fw" = "$FIRMWARE" ] || NEWER=yes

# the radio runs a build of the Modified kernel: the package's own by the item's name; an earlier build (earlier_*,
# earlier2_*) by the name without the package's number, and update=yes (the package holds a newer build)
runs_modified() {
	echo "fits=yes"
	if [ "$RUNS" = modified ] && [ -z "$ON5" ]; then
		echo "current=$MOD_NAME"
	else
		echo "current=$EARLIER_NAME"
		echo "update=yes"
	fi
}

unknown() {
	if [ -n "$NEWER" ]; then
		echo "fits=no"
		echo "why=The firmware contains a kernel that this package does not support. A newer kernel package is required."
		return
	fi
	echo "fits=yes"
	echo "status=This radio has a kernel unsupported by this toolkit."
	echo "add.install=--accept-unknown"
}

# the kernel that runs, by its build line
if [ -n "$R" ]; then run=`cat $R/test/uname_v`; else run=`uname -v`; fi
RUNS=
if [ "$run" = "$UNAME" ]; then
	RUNS=modified
elif { [ -n "$EARLIER_UNAME" ] && [ "$run" = "$EARLIER_UNAME" ]; } || { [ -n "$EARLIER2_UNAME" ] && [ "$run" = "$EARLIER2_UNAME" ]; }; then
	RUNS=earlier
elif [ "$run" = "$OWN_UNAME" ]; then
	RUNS=original
elif [ -n "$NEWER" ]; then
	# the firmware's own kernels are each the first build of their kind; the installer then compares the code
	case "$run" in "#1 PREEMPT RT "*) RUNS=original ;; esac
fi

K=; KO=; KP=
for d in $R/sys/class/ubi/ubi0_*; do
	n=`cat $d/name 2>/dev/null`
	[ "$n" = kernel ] && K=${d##*ubi0_}
	[ "$n" = kernel_prev ] && { KO=yes; KP=${d##*ubi0_}; }
done
# 1.0.10: no kernel is kept any more; install.sh leaves this mark in the memory until the restart
[ -f $R/tmp/kernelpkg.restart ] && KO=yes
# 1.0.7: a kernel volume on number 5, the number Standalone Radio Apps needs for its own volume (an earlier package's
# installer could put one there on a radio without the apps): said as update=yes, since installing the kernel again
# moves it to another number; a Modified kernel is then named without the package's number, as an earlier build is
ON5=
if [ "$K" = 5 ] || [ "$KP" = 5 ]; then ON5=yes; fi
# the Original kernel, running and on its volume: the Modified one is the update (1.0.9)
runs_original() {
	echo "fits=yes"
	echo "current=$ORIG_NAME"
	echo "update=yes"
}

# the installer has never run here: the build line alone
if [ -z "$KO" ]; then
	case $RUNS in
	modified|earlier) runs_modified ;;
	original) runs_original ;;
	*) unknown ;;
	esac
	exit 0
fi

KM=; KT=; KC=; KU=
if [ -n "$K" ]; then
	if [ -n "$R" ]; then
		N=$R/dev/vol_$K
	else
		N=/tmp/.kernelpkg_state
		mm=`cat /sys/class/ubi/ubi0_$K/dev`
		rm -f $N
		mknod $N c ${mm%%:*} ${mm##*:} 2>/dev/null || N=
	fi
	if [ -n "$N" ]; then
		KM=`dd if=$N bs=4096 2>/dev/null | head -c $SIZE | md5sum | cut -c1-32`
		KT=`dd if=$N bs=4096 skip=$SKIP count=$COUNT 2>/dev/null | tail -c +$FROM | head -c $LEN | md5sum | cut -c1-32`
		if [ -n "$NEWER" ]; then
			# a newer firmware's own kernel: its code, and the build line that follows it
			KC=`dd if=$N bs=4096 2>/dev/null | head -c $OWN_CODE_SIZE | md5sum | cut -c1-32`
			[ "$KC" != "$OWN_CODE_MD5" ] || KU=`dd if=$N bs=4096 skip=\`expr $OWN_CODE_SIZE / 4096\` count=2 2>/dev/null | tail -c +\`expr $OWN_CODE_SIZE % 4096 + 1\` | head -c 80 | sed -n 1p`
		fi
		[ -n "$R" ] || rm -f $N
	fi
fi

if [ -z "$KM" ]; then IS=unknown
elif [ "$KM" = "$MD5" ]; then IS=modified
elif [ "$KM" = "$EARLIER_MD5" ] || [ "$KM" = "$EARLIER2_MD5" ]; then IS=earlier
elif [ "$KM" = "$OWN_HEAD_MD5" ] && [ "$KT" = "$OWN_TAIL_MD5" ]; then IS=original; KU=$OWN_UNAME
elif [ "$KC" = "$OWN_CODE_MD5" ]; then IS=original
else IS=unknown
fi

# 0.1.5: current= only where the kernel that runs is the one the volume holds (the package's own build, an earlier
# build, or the Original); any other mix is restart= the volume's kernel, as after sh install.sh on a radio that ran
# an earlier build: the volume holds the package's build, the radio runs the earlier one until its restart
case $IS in
modified) if [ "$RUNS" = modified ]; then runs_modified; else echo "fits=yes"; echo "restart=$MOD_NAME"; fi ;;
earlier) if [ "$RUNS" = earlier ]; then runs_modified; else echo "fits=yes"; echo "restart=$EARLIER_NAME"; fi ;;
original) if [ "$run" = "$KU" ]; then runs_original; else echo "fits=yes"; echo "restart=$ORIG_NAME"; fi ;;
*) unknown ;;
esac
exit 0
