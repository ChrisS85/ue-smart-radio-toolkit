#!/bin/sh
# install.sh - Standalone Radio Apps: checks, installs and removes the package on a UE Smart Radio or Squeezebox Radio running Community Firmware 9.0.2 (busybox ash)
#
# Run on the radio as root, from the package folder:
#
#   sh install.sh                             check, then install (restart the radio afterwards)
#   sh install.sh --check                     check only, change nothing
#   sh install.sh --uninstall --keep-volume   take the package off; keep the apps volume, apps, stations and settings
#                                             (and the small originals in /etc/standaloneradioapps/own)
#   sh install.sh --uninstall                 take the package off and remove everything: the apps volume, the apps'
#                                             settings, sign-ins and caches, Standalone Base's data
#   --force                                   go on although a file this package installed was changed since
#
# Exit codes: 0 done (with --check: every check passed); 1 stopped by a check, nothing changed; 2 wrong usage;
# 3 stopped part way through a change: run the same command again; 4 restart the radio, then run the same command
# again; 5 the apps volume is ready: send the package files to /mnt/sbdata/.standaloneradioapps/payload and run again.
#
# Where things go: the applet tree, the files laid over firmware files and SDL_image on the apps volume
# (the UBI volume named sbdata, up to 521 blocks, mounted at /mnt/sbdata); the boot guard, its helpers, the catalog, the watchdog
# setting and the SDL_image start setting in /etc; one marked block in /etc/init.d/rcS.local, written at step 2 so
# that no guard starts while the install changes the radio; the package's own folder /etc/standaloneradioapps
# (VERSION, a copy of this installer, the receipt, own/ with the small originals, and the switch "on", written
# last). The boot guard lays the files of /mnt/sbdata/firmware/<firmware build>/ over the firmware's at each
# start, only for the build they were made for.
# Everything the install removes or replaces is first copied to /mnt/sbdata/.standaloneradioapps-pull (list: SUMS)
# for a computer to keep. Only the UBI volume named sbdata is ever made or removed; every other volume, the raw flash and
# the boot loader are never written.
# APPS_TEST_ROOT, APPS_TEST_TOOLS and APPS_TEST_UNION are for tests on another computer only: a folder that stands in
# for the radio's /, the folder of the stand-in tools (which must come first on the path), and a command told when a
# file was taken out of the writable layer.

#   --accept-bad-blocks (install, --check): go on although the flash has bad blocks, set aside by the radio, while it
#   still has spare blocks for more

# Lines for the UE Smart Radio Toolkit (0.1.12), beside the sentences for people: "NEED payload <folder>" with exit 5,
# send the package's payload/ there (the files go to <folder>/payload/...) and run again; "KEEP <folder>", the copies
# of what was removed or replaced are in that folder (list SUMS), for the computer. The install keeps package.ini and
# state.sh in /etc/standaloneradioapps beside its copy of the installer; Remove deletes them with the rest.

# From 1.0.15 the package goes on the firmware it was made from (VERSION, firmware) and on newer ones whose files that
# it replaces are still the same. The folder /mnt/sbdata/firmware/<firmware build> is named for the radio's firmware,
# and /etc/standaloneradioapps/firmware says which one the apps were installed on: after a firmware update they wait
# until the package is installed again.

R=${APPS_TEST_ROOT:-}
test -n "$R" || PATH=/sbin:/bin:/usr/sbin:/usr/bin
PKG=`cd "$(dirname "$0")" && pwd`
ETC=$R/etc
HOME_DIR=$ETC/standaloneradioapps
OWN=$HOME_DIR/own
FLAG=$HOME_DIR/on
STATE=$HOME_DIR/state
# STORE: the writable layer itself. On a radio the system runs inside a unionfs (/linuxrc: dirs=/mnt/storage=rw:/=ro,
# then chroot /mnt/overlay), and inside it the path /mnt/storage is the union's own view: a change made there lands in
# a folder mnt/storage within the layer and leaves the layer's real files as they were (every
# removal only writes a .wh. marker). open_store reaches the layer by mounting its volume a second time. SVIEW: the path
# /mnt/storage as the radio's own scripts see it, for the one link they use through it. In a test root both are the
# fake radio's mnt/storage.
STORE=$R/mnt/storage
SVIEW=$R/mnt/storage
STORE_MNT=""
VOL=$R/mnt/sbdata
STAGE=$VOL/.standaloneradioapps
PULL=$VOL/.standaloneradioapps-pull
TRASH=$VOL/.standaloneradioapps-trash
APPLETS=$R/usr/share/jive/applets
SB=$ETC/standalonebase
USERPATH=$ETC/squeezeplay/userpath
SETTINGS=$USERPATH/settings
RCL=$ETC/init.d/rcS.local
MOUNTS=$R/proc/mounts
FWMNT=$R/tmp/standaloneradioapps-fw
FWDEV=/dev/mtdblock:cramfs
VOL_NAME=sbdata
# the size of a new apps volume where the flash has the room; check_volume makes it smaller where it has not
VOL_LEBS=521
# the least an apps volume must have: the apps, an update of them beside the old ones, and a firmware file
VOL_MIN=430
VMNT=$R/tmp/standaloneradioapps-vol
# KB that an install needs on an apps volume in use, and the pictures the interface keeps there
VOL_ROOM=30720
PICTURES=$R/mnt/sbdata/cache/svg-render
LEB=129024
MIN_IO=2048
KERNEL=2.6.26.8-rt16
MARK="Standalone Radio Apps"
APPS="StandaloneBase StandaloneRadio SiriusXM IHeartRadio Pandora LiveOne AirPlay SoundCloud Bandcamp"
# the apps' settings files and folders under /etc/squeezeplay/userpath, removed by "Remove everything"
APP_SETTINGS="StandaloneBase StandaloneRadio SiriusXM IHeartRadio Pandora LiveOne AirPlay SoundCloud Bandcamp"
SERVER_SETTINGS="ChooseMusicSource Playback SlimDiscovery"
ETC_FILES="/etc/standalonebase/storage-boot.sh /etc/standalonebase/storage-rebase.sh /etc/standalonebase/sb-storage-helper /etc/standalonebase/config.json /etc/watchdog.conf /etc/squeezeplay/config"
# md5 of /etc files that earlier manual installs put on a radio: the SDL_image start setting
EARLIER_ETC="c0449ff8cab9089c647911fb20a47d8a"
FORCE=""
KEEPVOL=""

say() { echo "$*"; }
step() { echo "STEP $*"; }
stop() { echo "STOPPED: $*"; echo "Nothing was changed."; fw_image_off; exit 1; }
fail() { echo "FAILED: $*"; echo "The change stopped part way: run the same command again."; exit 3; }
usage() { say "usage: sh install.sh [--check] [--force] [--accept-bad-blocks]  |  sh install.sh --uninstall [--keep-volume] [--force]"; exit 2; }

find_volume() {
	# the apps volume is known by its name, whatever its number. With none on the radio: the number a new one gets, 5
	# (where Standalone Base looks for it too), or the next free one when something else has 5
	VOL_ID=
	for fv in $R/sys/class/ubi/ubi0_*; do
		[ "`cat $fv/name 2>/dev/null`" = $VOL_NAME ] && VOL_ID=${fv##*_}
	done
	if [ -z "$VOL_ID" ]; then
		VOL_ID=5
		while [ -e $R/sys/class/ubi/ubi0_$VOL_ID ]; do VOL_ID=`expr $VOL_ID + 1`; done
	fi
	SYSV=$R/sys/class/ubi/ubi0_$VOL_ID
	VOL_DEV=/dev/ubi0_$VOL_ID
}
find_volume

md5() { md5sum "$1" 2>/dev/null | cut -c1-32; }
same() { s1=`md5 "$1"`; s2=`md5 "$2"`; [ -n "$s1" ] && [ "$s1" = "$s2" ]; }
fwline() { sed -n 1p $ETC/squeezeos.version 2>/dev/null; }
mounted_at() { awk -v t="$1" '$2 == t { f = 1 } END { exit !f }' $MOUNTS 2>/dev/null; }
volume_at() { awk -v t="$1" -v d=$VOL_DEV '$2 == t && ($1 == "ubi0:sbdata" || $1 == d) { f = 1 } END { exit !f }' $MOUNTS 2>/dev/null; }
volume_anywhere() { awk -v d=$VOL_DEV '($1 == "ubi0:sbdata" || $1 == d) { f = 1 } END { exit !f }' $MOUNTS 2>/dev/null; }
link_of() { ls -l "$1" 2>/dev/null | sed 's/.* -> //'; }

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

from_byte() {
	# file $1 from offset $2 on. By whole blocks first: the radio's BusyBox gives the wrong part of a file for a large
	# number after "tail -c +"
	dd if="$1" bs=4096 skip=`expr $2 / 4096` 2>/dev/null | tail -c +`expr $2 % 4096 + 1`
}

md5_unstamped() {
	# the md5 of file $1 without the byte ranges that follow (offset:length, in order): a program without its build
	# date, so that a rebuild of the same program is known as such
	uf=$1; shift; ua=0
	{
		for ur in "$@"; do
			uo=${ur%%:*}
			from_byte "$uf" $ua | head -c `expr $uo - $ua`
			ua=`expr $uo + ${ur##*:}`
		done
		from_byte "$uf" $ua
	} 2>/dev/null | md5sum | cut -c1-32
}

on_volume() {
	# where package path $1 is on the radio: the files laid over the firmware are in a folder named for the firmware
	# the package was installed on ($TAG), in the package in one named for the firmware it was made from ($BTAG)
	case $1 in /mnt/sbdata/firmware/$BTAG/*) echo "/mnt/sbdata/firmware/$TAG/${1#/mnt/sbdata/firmware/$BTAG/}" ;; *) echo "$1" ;; esac
}

open_store() {
	# the writable layer, mounted a second time at a folder of our own (the same volume, the same files); in a test root
	# APPS_TEST_STORE may name the fake radio's real layer when its mnt/storage stands for the union's view
	if [ -n "$R" ]; then STORE=${APPS_TEST_STORE:-$R/mnt/storage}; return 0; fi
	dev=`awk '$2 == "/mnt/storage" && $3 == "ubifs" { print $1; exit }' /proc/mounts`
	[ -n "$dev" ] || stop "the radio's writable layer was not found in /proc/mounts"
	STORE_MNT=/tmp/standaloneradioapps.store
	if ! mounted_at $STORE_MNT; then
		mkdir -p $STORE_MNT && mount -t ubifs "$dev" $STORE_MNT 2>/dev/null || stop "could not open the radio's writable layer ($dev)"
	fi
	[ -d $STORE_MNT/etc ] || stop "the radio's writable layer has no /etc"
	STORE=$STORE_MNT
}

close_store() {
	[ -n "$STORE_MNT" ] && mounted_at $STORE_MNT && { sync; umount $STORE_MNT 2>/dev/null; rmdir $STORE_MNT 2>/dev/null; }
	return 0
}

if [ -n "$R" ]; then
	# a test root: every tool that changes the flash or mounts must be a stand-in
	for t in ubinfo ubimkvol ubiupdatevol ubirmvol mount umount df id; do
		[ -n "$APPS_TEST_TOOLS" ] && [ "`command -v $t`" = "$APPS_TEST_TOOLS/$t" ] || { echo "test root without the stand-in $t first on the path"; exit 2; }
	done
fi

SRCV=$PKG/VERSION
ONRADIO=""
[ "$PKG" = "$HOME_DIR" ] && ONRADIO=1

vfiles() { awk '$1 == "file" { print $2, $3, $4 }' "$1"; }
want() { awk -v p="$1" '$1 == "file" && $2 == p { print $3 }' "$SRCV"; }

src_of() {
	# where the package's copy of radio path $1 is: the package folder, or the staging folder on the volume
	if [ -f "$PKG/payload$1" ]; then echo "$PKG/payload$1"
	elif [ -f "$STAGE/payload$1" ]; then echo "$STAGE/payload$1"
	fi
}

receipt() { mkdir -p $HOME_DIR && echo "$*" >> $HOME_DIR/receipt.new || fail "could not write $HOME_DIR/receipt.new"; }

put() {
	# $1 source, $2 destination, $3 mode: written beside the destination, checked, renamed into place; recorded
	before=`md5 "$2"`
	cp "$1" "$2.new" && chmod $3 "$2.new" && same "$2.new" "$1" && mv "$2.new" "$2" || fail "could not write $2"
	receipt "put ${2#$R} ${before:--} `md5 "$2"`"
}

uncover() {
	# $1 a path below /: the copy in the writable layer removed, so that the firmware's own shows again (or nothing)
	[ -e "$STORE$1" ] || [ -L "$STORE$1" ] || return 1
	rm -rf "$STORE$1"
	[ ! -e "$STORE$1" ] && [ ! -L "$STORE$1" ] || fail "could not remove $STORE$1"
	receipt "removed $1 from the writable layer"
	if [ -n "$APPS_TEST_UNION" ]; then $APPS_TEST_UNION "$R" "$1"; fi
	return 0
}

pulled() { [ -f "$PULL/SUMS" ] && awk -v p="$1" '$2 == p { f = 1 } END { exit !f }' "$PULL/SUMS"; }

pull() {
	# $1 a radio path (file, link or folder): copied once into the pull folder for the computer, its md5 in SUMS; $2, when
	# given, the file that holds what $1 held before this install (rcS.local, kept at step 2 before our block went in)
	# a path of the writable layer (/mnt/storage/...) is read from the layer itself (open_store), not through the
	# union's view; its name in SUMS stays /mnt/storage/...
	# (/mnt/storage/standalonebase is the one path the radio's scripts use through the view: read there)
	case "$1" in /mnt/storage/standalonebase*) psp=$R$1 ;; /mnt/storage/*) psp=$STORE${1#/mnt/storage} ;; *) psp=$R$1 ;; esac
	if [ -z "$2" ] && [ -L "$psp" ]; then
		pulled "$1" || echo "link $1 `link_of "$psp"`" >> $PULL/SUMS || fail "could not write $PULL/SUMS"
		return 0
	fi
	if [ -z "$2" ] && [ -d "$psp" ]; then
		# the names first: the calls below share these variables
		pl=`find "$psp" -type f -o -type l | awk -v p="$psp" -v n="$1" 'index($0, p) == 1 { print n substr($0, length(p) + 1) }'`
		while read -r pf; do
			[ -n "$pf" ] && pull "$pf"
		done <<EOF
$pl
EOF
		return 0
	fi
	psrc=${2:-$psp}
	[ -f "$psrc" ] || return 0
	pulled "$1" && return 0
	mkdir -p "$PULL`dirname "$1"`" || fail "could not make the pull folder"
	cp "$psrc" "$PULL$1.part" && same "$PULL$1.part" "$psrc" && mv "$PULL$1.part" "$PULL$1" || fail "could not copy $1 to $PULL"
	echo "`md5 "$PULL$1"` $1" >> $PULL/SUMS || fail "could not write $PULL/SUMS"
}

# ---- the flash -------------------------------------------------------------------------------------------------

read_ubi() {
	UBI=`ubinfo /dev/ubi0 -a 2>/dev/null`
	U_LEB=`echo "$UBI" | awk '/^Logical eraseblock size:/ { print $4 }'`
	U_FREE=`echo "$UBI" | awk '/^Amount of available logical eraseblocks:/ { print $6 }'`
	U_BAD=`echo "$UBI" | awk '/^Count of bad physical eraseblocks:/ { print $6 }'`
	U_RSVD=`echo "$UBI" | awk '/^Count of reserved physical eraseblocks:/ { print $6 }'`
	U_MINIO=`echo "$UBI" | awk '/^Minimum input\/output unit size:/ { print $5 }'`
	# one line per volume: id blocks type name
	U_VOLS=`echo "$UBI" | awk '/^Volume ID:/ { id = $3 } /^Type:/ { ty = $2 } /^Size:/ { sz = $2 } /^Name:/ { print id, sz, ty, $2 }'`
}

vol_field() { echo "$U_VOLS" | awk -v i="$1" -v n="$2" '$1 == i { print $n }'; }
vol_named() { echo "$U_VOLS" | awk -v v="$1" '$4 == v { print $2 }'; }

volume_holds() {
	# what is on an apps volume that this package has no record of, looked at read only: 0 nothing or apps, 1 something
	# else, 2 it does not open
	hat=$VOL; hon=
	if ! volume_at $VOL; then
		hat=$VMNT; hon=1
		mkdir -p $VMNT 2>/dev/null
		mount -t ubifs -o ro ubi0:$VOL_NAME $VMNT 2>/dev/null || { rmdir $VMNT 2>/dev/null; return 2; }
	fi
	hrc=1
	[ -n "`ls -A $hat 2>/dev/null`" ] || hrc=0
	for h in applets config firmware cache sdl_image crashlogs .standaloneradioapps .toolkit_firmware; do
		[ -e $hat/$h ] && hrc=0
	done
	[ -z "$hon" ] || { umount $VMNT; rmdir $VMNT 2>/dev/null; }
	return $hrc
}

check_volume() {
	# sets VOLPLAN: create (no volume named sbdata) or adopt (there is one)
	read_ubi
	find_volume
	[ -n "$U_LEB" ] && [ -n "$U_FREE" ] || stop "the radio's flash could not be read (ubinfo)"
	[ "$U_LEB" = "$LEB" ] || stop "the flash's block size is $U_LEB bytes, not $LEB"
	[ "$U_MINIO" = "$MIN_IO" ] || stop "the flash's minimum write is $U_MINIO bytes, not $MIN_IO"
	# bad blocks (0.1.4): the radio's flash layer (UBI) never uses a bad block and keeps spare blocks for blocks that go
	# bad later; while spares are left, writing is as safe as on a flash without bad blocks. The person is told and
	# accepts (--accept-bad-blocks); with no spare left the package makes no volume
	[ -n "$U_BAD" ] && [ -n "$U_RSVD" ] || stop "the flash's bad block count could not be read (ubinfo)"
	if [ "$U_BAD" != 0 ]; then
		[ "$U_RSVD" -gt 0 ] || stop "the flash has $U_BAD bad blocks and no spare blocks left for more; the package makes no volume on it"
		[ -n "$ACCEPTBAD" ] || stop "the flash has $U_BAD bad blocks, set aside by the radio, and $U_RSVD spare blocks for more; to install all the same, run with --accept-bad-blocks"
		say "flash: $U_BAD bad blocks set aside by the radio, $U_RSVD spare blocks left (accepted)"
	fi
	if [ "`vol_field $VOL_ID 4`" = $VOL_NAME ]; then
		have=`vol_field $VOL_ID 2`
		[ "$have" -ge $VOL_MIN ] || stop "the flash partition \"$VOL_NAME\" is too small for the apps: $have blocks, $VOL_MIN needed"
		[ "`vol_field $VOL_ID 3`" = dynamic ] || stop "the apps volume is not a dynamic volume"
		[ "`cat $SYSV/corrupted 2>/dev/null`" = 0 ] || stop "the apps volume is marked corrupted"
		[ "`cat $SYSV/upd_marker 2>/dev/null`" = 0 ] || [ -f $STATE/vol-created ] || stop "the apps volume has its update marker set"
		VOLPLAN=adopt
	else
		[ -z "`vol_field $VOL_ID 4`" ] && [ -z "`vol_named $VOL_NAME`" ] || stop "the radio's flash partitions could not be read"
		[ "$U_FREE" -ge "$VOL_MIN" ] || stop "not enough free room in the flash: $U_FREE blocks free, $VOL_MIN needed"
		# the radio's own updater must still have room for a firmware image of today's size: it frees the backup slot
		k=`vol_named kernel`; c=`vol_named cramfs`
		[ -n "$k" ] && [ -n "$c" ] || stop "the flash has no volumes named kernel and cramfs"
		freed=0
		for v in kernel_bak cramfs_bak kernel_upg cramfs_upg; do
			b=`vol_named $v`
			[ -n "$b" ] && freed=`expr $freed + $b`
		done
		need=`expr $k + $c`
		left=`expr $U_FREE - $VOL_MIN + $freed`
		[ $left -ge $need ] || stop "with the apps volume the radio's firmware updater would lack room ($left blocks for an image of $need)"
		# as large as fits beside such an image and 10 blocks more, for a larger one later, and with 26 blocks left free:
		# a kernel is written beside the one in use. Never above the full size
		room=`expr $U_FREE + $freed - $need - 10`
		[ `expr $U_FREE - 26` -ge $room ] || room=`expr $U_FREE - 26`
		[ $room -ge $VOL_MIN ] || room=$VOL_MIN
		[ $room -ge $VOL_LEBS ] || VOL_LEBS=$room
		# the updater opens partitions 0 to 9 only: the boot loader and the flash as a whole, the volumes that stay, the
		# apps volume, and the new firmware's two
		stay=`echo "$U_VOLS" | awk '$4 != "" && $4 !~ /^(kernel|cramfs)_(bak|upg)$/ { n++ } END { print n + 0 }'`
		[ `expr $stay + 5` -le 10 ] || stop "the radio contains too many flash partitions for the apps ($stay)"
		VOLPLAN=create
	fi
	if mounted_at $VOL && ! volume_at $VOL; then stop "something that is not the apps volume is mounted on /mnt/sbdata"; fi
	if ! mounted_at $VOL && volume_anywhere; then stop "the apps volume is mounted somewhere other than /mnt/sbdata"; fi
	# a volume that this package did not make or use before is looked into: only an empty one or one with apps is taken
	if [ $VOLPLAN = adopt ] && [ ! -d $OWN ] && [ ! -f $HOME_DIR/VERSION ] && [ ! -f $HOME_DIR/receipt.new ] && [ ! -f $STATE/vol-created ]; then
		volume_holds
		case $? in
		1) stop "the flash partition \"$VOL_NAME\" contains files that do not belong to the apps" ;;
		2) stop "the flash partition \"$VOL_NAME\" could not be opened" ;;
		esac
	fi
	return 0
}

blank_image() {
	b=`src_of /mnt/sbdata/applets/StandaloneBase/sbdata-empty.ubifs`
	[ -n "$b" ] && [ "`md5 "$b"`" = "`want /mnt/sbdata/applets/StandaloneBase/sbdata-empty.ubifs`" ] && echo "$b"
}

make_volume() {
	mkdir -p $STATE || fail "could not make $STATE"
	if [ $VOLPLAN = create ]; then
		blank=`blank_image`
		[ -n "$blank" ] || fail "the blank volume image is missing or damaged"
		before=`echo "$U_VOLS" | awk -v i=$VOL_ID '$1 != i'`
		: > $STATE/vol-created || fail "could not write $STATE/vol-created"
		say "making the apps volume: ID $VOL_ID, $VOL_NAME, $VOL_LEBS blocks"
		ubimkvol /dev/ubi0 -n $VOL_ID -N $VOL_NAME -S $VOL_LEBS -t dynamic || fail "ubimkvol did not make the apps volume"
		read_ubi
		[ "`echo "$U_VOLS" | awk -v i=$VOL_ID '$1 != i'`" = "$before" ] || fail "the radio's other volumes read differently after making the apps volume; stopped"
		if [ "`cat $SYSV/name 2>/dev/null`" != $VOL_NAME ] || [ "`cat $SYSV/type 2>/dev/null`" != dynamic ] || [ "`cat $SYSV/reserved_ebs 2>/dev/null`" != $VOL_LEBS ] || [ "`cat $SYSV/corrupted 2>/dev/null`" != 0 ]; then
			# only a new, empty volume that reads wrong is taken away again, and only when it is named sbdata
			[ "`cat $SYSV/name 2>/dev/null`" = $VOL_NAME ] && ubirmvol /dev/ubi0 -n $VOL_ID
			rm -f $STATE/vol-created
			fail "the new apps volume read wrong; it was removed again"
		fi
		receipt "volume made $VOL_ID $VOL_NAME $VOL_LEBS"
	fi
	if [ -f $STATE/vol-created ] && [ ! -f $STATE/vol-formatted ]; then
		volume_at $VOL && fail "the apps volume is mounted before it was formatted"
		blank=`blank_image`
		[ -n "$blank" ] || fail "the blank volume image is missing or damaged"
		ubiupdatevol $VOL_DEV "$blank" || fail "ubiupdatevol did not write the blank image"
		[ "`cat $SYSV/corrupted 2>/dev/null`" = 0 ] && [ "`cat $SYSV/upd_marker 2>/dev/null`" = 0 ] || fail "the apps volume reads corrupted after formatting"
		: > $STATE/vol-formatted || fail "could not write $STATE/vol-formatted"
		receipt "volume formatted from the blank image"
	fi
}

mount_volume() {
	if ! volume_at $VOL; then
		mkdir -p $VOL || fail "could not make $VOL"
		mount -t ubifs ubi0:sbdata $VOL || fail "the apps volume did not mount"
	fi
	volume_at $VOL || fail "the apps volume is not mounted at /mnt/sbdata"
}

fw_image() {
	# the running firmware's own root image, mounted read only (as storage-rebase.sh does), to read its stock files
	mkdir -p $FWMNT || return 1
	mounted_at $FWMNT || mount -t cramfs -o ro $FWDEV $FWMNT || { rmdir $FWMNT 2>/dev/null; return 1; }
	[ "`sed -n 1p $FWMNT/etc/squeezeos.version 2>/dev/null`" = "`fwline`" ] || { fw_image_off; return 1; }
}
fw_image_off() { if mounted_at $FWMNT; then umount $FWMNT; fi; rmdir $FWMNT 2>/dev/null; return 0; }

stock_path() {
	# the firmware file a package file is laid over: its path in the firmware image
	case $1 in
	/mnt/sbdata/applets/*) echo "/usr/share/jive/applets/${1#/mnt/sbdata/applets/}" ;;
	/mnt/sbdata/firmware/*/*) sr=${1#/mnt/sbdata/firmware/}; echo "/${sr#*/}" ;;
	*) echo "$1" ;;
	esac
}

vol_free() { df -k $VOL 2>/dev/null | awk 'NR > 1 { l = l " " $0 } END { n = split(l, f); if (n >= 6) print f[n - 2] }'; }
kb_of() { [ ! -e "$1" ] || du -sk "$1" 2>/dev/null | awk '{ print $1 }'; }

check_room() {
	# an apps volume in use: the package, the new applet tree beside the old one and the copies need this much
	# (measured with 1.0.22: 11, 15 and at most 4 MB). What an install that was cut off left there counts as room
	# (it is used or replaced), and the stored pictures (they are deleted when the room is needed, and made again)
	[ $VOLPLAN = adopt ] && volume_at $VOL || return 0
	vf=`vol_free`
	[ -n "$vf" ] || stop "the free space on the radio could not be read (df)"
	[ $vf -lt $VOL_ROOM ] || return 0
	for d in $STAGE $VOL/applets.new $VOL/applets.old $PICTURES; do
		dk=`kb_of $d`
		vf=`expr $vf + ${dk:-0}`
	done
	[ $vf -ge $VOL_ROOM ] || stop "The radio does not have enough free space. `expr $VOL_ROOM / 1024` MB is required, `expr $vf / 1024` MB is free."
}

make_room() {
	# before the package is copied to the volume
	vf=`vol_free`
	[ -n "$vf" ] && [ $vf -lt $VOL_ROOM ] || return 0
	rm -rf $VOL/applets.new
	[ ! -d $PICTURES ] || find $PICTURES -type f -exec rm -f {} \;
	say "apps volume: `vol_free` KB free"
}

# ---- checks --------------------------------------------------------------------------------------------------

check() {
	[ "`id -u`" = "0" ] || stop "run as root"
	[ -f "$SRCV" ] || stop "missing from the package: VERSION"
	osv=`fwline`
	# the firmware the package was made from is the oldest it goes on; a newer one is judged by its files, below
	made=`sed -n 's/^firmware //p' "$SRCV"`
	[ -n "$made" ] || stop "VERSION names no firmware"
	if ! fw_fits "$osv" "$made"; then
		say "firmware on this radio: $osv"
		stop "Standalone Radio Apps requires Community Firmware $made or newer. Install the required firmware first."
	fi
	MADE=$made
	BTAG=`echo "$made" | tr ' ' '_'`
	grep -q -E 'Hardware[[:space:]]*:[[:space:]]*(Baby|Logitech MX25 Baby Board)' $R/proc/cpuinfo 2>/dev/null || stop "this is not a UE Smart Radio or Squeezebox Radio"
	[ "`cat $R/proc/sys/kernel/osrelease 2>/dev/null`" = "$KERNEL" ] || stop "the kernel is not $KERNEL"
	! grep -q cramfs_bak $R/proc/cmdline 2>/dev/null || stop "the radio is running its backup firmware; start it normally first"
	up=`cut -d. -f1 $R/proc/uptime 2>/dev/null`
	[ -n "$up" ] && [ "$up" -ge 90 ] || stop "the radio has been up less than 90 seconds; run again in a minute"
	[ "`md5 "$PKG/install.sh"`" = "`sed -n 's/^installer //p' "$SRCV"`" ] || stop "install.sh does not match its checksum in VERSION"
	LIST=`vfiles "$SRCV"`
	MISSING=0
	bad=""
	while read -r p m s; do
		f=`src_of $p`
		if [ -z "$f" ]; then MISSING=`expr $MISSING + 1`; continue; fi
		[ "`md5 "$f"`" = "$m" ] || bad="$bad $p"
	done <<EOF
$LIST
EOF
	[ -z "$bad" ] || stop "package files that do not match VERSION:$bad"
	check_volume
	if [ $VOLPLAN = create ] && [ -z "`src_of /mnt/sbdata/applets/StandaloneBase/sbdata-empty.ubifs`" ]; then
		stop "missing from the package: the blank volume image (payload/mnt/sbdata/applets/StandaloneBase/sbdata-empty.ubifs)"
	fi
	# every firmware file the package replaces must be the one it was made for, read from the firmware image: the same
	# file, or the same program built again (VERSION, stamp: where its build date is). A program that is really another
	# one and that the apps can do without replacing (VERSION, optional) stays the firmware's own; any other file that
	# is really another one stops the install
	fw_image || stop "the running firmware's root image could not be read ($FWDEV)"
	diff=""
	SKIP=""
	while read -r p m s; do
		[ "$s" = "-" ] && continue
		sp=`stock_path $p`
		[ "`md5 "$FWMNT$sp"`" = "$s" ] && continue
		st=`awk -v p="$sp" '$1 == "stamp" && $2 == p { $1 = ""; $2 = ""; print }' "$SRCV"`
		if [ -n "$st" ] && [ -f "$FWMNT$sp" ]; then
			set -- $st
			sm=$1; shift
			[ "`md5_unstamped "$FWMNT$sp" "$@"`" = "$sm" ] && continue
		fi
		if grep -q "^optional $sp\$" "$SRCV"; then SKIP="$SKIP ${sp#/}"; else diff="$diff $sp"; fi
	done <<EOF
$LIST
EOF
	# an applet of the firmware's with the name of one of ours
	for a in $APPS; do [ ! -e $FWMNT/usr/share/jive/applets/$a ] || diff="$diff /usr/share/jive/applets/$a"; done
	FWZ=`link_of $FWMNT/usr/lib/libz.so.1`
	fw_image_off
	if [ -n "$diff" ]; then
		say "changed in firmware $osv:$diff"
		stop "The firmware contains files unsupported by the apps package. A newer version of the apps package is required."
	fi
	[ -z "$SKIP" ] || say "left as firmware $osv has them:$SKIP"
	# files this package installed and that were changed since
	if [ -f $HOME_DIR/receipt ]; then
		for p in $ETC_FILES; do
			[ -f $R$p ] || continue
			had=`awk -v p="$p" '$1 == "put" && $2 == p { m = $4 } END { print m }' $HOME_DIR/receipt`
			now=`md5 $R$p`
			if [ -n "$had" ] && [ "$now" != "$had" ] && [ "$now" != "`want $p`" ]; then
				[ -n "$FORCE" ] || stop "$p was installed by this package and has been changed since (md5 $now). Run with --force to replace it"
				say "warning: $p changed since this package installed it; replaced (--force)"
			fi
		done
	fi
	# space in /etc: the files written there and the kept originals, with 64 KB to spare
	need=80
	for p in $ETC_FILES; do
		f=`src_of $p`
		[ -n "$f" ] || continue
		b=`wc -c < "$f"`
		need=`expr $need + \( $b + 4095 \) / 4096 \* 4`
	done
	free=`df -k $ETC 2>/dev/null | awk 'NR > 1 { l = l " " $0 } END { n = split(l, f); if (n >= 6) print f[n - 2] }'`
	[ -n "$free" ] || stop "the free space on the radio could not be read (df)"
	[ $free -ge $need ] || stop "not enough space in the radio's writable layer: $free KB free, $need KB needed"
	check_room
	# what is on the radio now
	KIND="a stock radio"
	if [ -f $HOME_DIR/VERSION ]; then KIND="Standalone Radio Apps `sed -n 1p $HOME_DIR/VERSION | awk '{ print $4 }'` (upgrade)"
	elif [ $VOLPLAN = adopt ] && [ -d $OWN ]; then KIND="the apps volume and the originals an earlier Remove kept (reused)"
	elif [ $VOLPLAN = adopt ]; then KIND="an apps volume made by hand (adopted; the hand install's files are moved onto it)"
	elif [ -d $STORE/usr/share/jive/applets/StandaloneBase ]; then KIND="the author's Standalone Base in the writable layer (replaced; his files go to the pull folder)"
	fi
	if grep -q '"standalone_base_version": *"0\.7\.5"' $STORE/usr/share/jive/applets/StandaloneBase/config.json 2>/dev/null; then
		say "note: the author's Standalone Base 0.7.5 is on the radio (by his own note it can restart a radio over and over); it is replaced"
	fi
	say "radio: $KIND; apps volume: $VOLPLAN"
	[ $MISSING = 0 ] || say "package files not here yet: $MISSING (to be sent to /mnt/sbdata/.standaloneradioapps/payload after the volume step)"
	say "checks passed: firmware $osv, kernel $KERNEL, flash $U_FREE blocks free, $free KB free in the writable layer, files match VERSION"
	say "package: `sed -n 1p "$SRCV"`"
}

check_installed() {
	# --check from the copy kept on the radio: what is installed and what the radio does with it now
	[ "`id -u`" = "0" ] || stop "run as root"
	[ -f $HOME_DIR/VERSION ] || stop "Standalone Radio Apps is not installed"
	SRCV=$HOME_DIR/VERSION
	say "installed: `sed -n 1p $SRCV`"
	if [ -f $FLAG ]; then say "switched on"; else say "switched off ($FLAG does not exist)"; fi
	[ ! -f $HOME_DIR/remove-volume ] || say "a Remove is half done: restart the radio, then run install.sh --uninstall again"
	made=`sed -n 's/^firmware //p' $SRCV`
	BTAG=`echo "$made" | tr ' ' '_'`
	# the firmware the apps were installed on (a package before 1.0.15 went on the one it was made from only)
	on=`sed -n 1p $HOME_DIR/firmware 2>/dev/null`
	on=${on:-$made}
	TAG=`echo "$on" | tr ' ' '_'`
	[ "`fwline`" = "$on" ] || say "the radio runs firmware \"`fwline`\"; the apps were installed on \"$on\" and wait until they are installed again"
	if volume_at $VOL; then
		n=0; bad=0
		while read -r p m s; do
			[ -n "$p" ] || continue
			# written by the install for the radio's own firmware
			case $p in /mnt/sbdata/firmware/$BTAG/.binds|/mnt/sbdata/firmware/$BTAG/.firmware) continue ;; esac
			n=`expr $n + 1`
			[ "`md5 $R\`on_volume $p\``" = "$m" ] || bad=`expr $bad + 1`
		done <<EOF
`vfiles $SRCV | grep -v '^/etc/standalonebase/config.json '`
EOF
		say "files: $n checked, $bad differ from VERSION"
	else
		say "the apps volume is not mounted"
	fi
	if volume_at $APPLETS; then say "the apps are laid over the firmware at this start"; else say "the apps are not laid over the firmware at this start"; fi
}

# ---- install -------------------------------------------------------------------------------------------------

stage() {
	# the package's files on the apps volume, each checked against VERSION (never in RAM: the radio has too little)
	mkdir -p $STAGE/payload || fail "could not make $STAGE"
	missing=0
	while read -r p m s; do
		[ -n "$p" ] || continue
		d=$STAGE/payload$p
		[ "`md5 "$d"`" = "$m" ] && continue
		if [ -f "$PKG/payload$p" ]; then
			mkdir -p "`dirname "$d"`" && cp "$PKG/payload$p" "$d.part" && mv "$d.part" "$d" || fail "could not copy $p to $STAGE"
			[ "`md5 "$d"`" = "$m" ] || fail "$d does not match VERSION after copying"
		else
			missing=`expr $missing + 1`
		fi
	done <<EOF
`vfiles "$SRCV"`
EOF
	if [ $missing != 0 ]; then
		echo "NEED payload ${STAGE#$R}"
		echo "STAGE: $missing package files are not on the radio yet: send them to ${STAGE#$R}/payload/ and run again"
		exit 5
	fi
	if [ "$PKG" != "$STAGE" ]; then
		cp "$SRCV" $STAGE/VERSION.part && mv $STAGE/VERSION.part $STAGE/VERSION || fail "could not copy VERSION to $STAGE"
		cp "$PKG/install.sh" $STAGE/install.sh.part && mv $STAGE/install.sh.part $STAGE/install.sh || fail "could not copy install.sh to $STAGE"
		# the package's description for the Toolkit, when the package has one (kept beside the installer at step 11)
		for n in package.ini state.sh; do
			rm -f $STAGE/$n
			[ -f "$PKG/$n" ] || continue
			cp "$PKG/$n" $STAGE/$n.part && mv $STAGE/$n.part $STAGE/$n || fail "could not copy $n to $STAGE"
		done
	fi
	PKG=$STAGE
	SRCV=$STAGE/VERSION
	sync
}

fw_applet_rels() {
	# the firmware applet files the package changes, under /usr/share/jive/applets
	awk '$1 == "file" && $4 != "-" && $2 ~ "^/mnt/sbdata/applets/" { sub("^/mnt/sbdata/applets/", "", $2); print $2 }' "$SRCV"
}

store_removals() {
	# what goes out of the writable layer outside /etc: the apps' folders, the changed firmware applet files, the files
	# the guard now lays over the firmware, and an earlier manual install's zlib link and file and repair.sh diagnostic
	for a in $APPS; do
		[ -e $STORE/usr/share/jive/applets/$a ] && echo /usr/share/jive/applets/$a
	done
	for r in `fw_applet_rels`; do
		[ -e $STORE/usr/share/jive/applets/$r ] && echo /usr/share/jive/applets/$r
	done
	for r in `cat $STAGE/payload/mnt/sbdata/firmware/$BTAG/.binds`; do
		if [ -e $STORE/$r ] || [ -L $STORE/$r ]; then echo /$r; fi
	done
	if [ -L $STORE/usr/lib/libz.so.1 ] || [ -f $STORE/usr/lib/libz.so.1 ]; then echo /usr/lib/libz.so.1; fi
	[ -e $STORE/usr/lib/libz.so.1.4 ] && echo /usr/lib/libz.so.1.4
	# a diagnostic repair.sh from an earlier manual install (its header names it repair_wdlog.sh) is not part of the
	# package; with it gone the firmware's own repair.sh shows again
	if [ -f $STORE/usr/sbin/repair.sh ] && grep -q 'repair_wdlog\.sh' $STORE/usr/sbin/repair.sh; then echo /usr/sbin/repair.sh; fi
	return 0
}

keep_copy() {
	# $1 copied to $2 whole or not at all: a power cut leaves no half copy that a run again would keep as the original
	cp "$1" "$2.part" && same "$2.part" "$1" && mv "$2.part" "$2" || fail "could not keep $1"
}

keep_rcl() {
	# rcS.local before the package: own/ keeps the first one ever (or that there was none), before our block goes in
	mkdir -p $OWN || fail "could not make $OWN"
	if [ ! -f $OWN/rcS.local ] && [ ! -f $OWN/rcS.local.none ]; then
		if [ -f $RCL ]; then keep_copy $RCL $OWN/rcS.local; else : > $OWN/rcS.local.none || fail "could not write $OWN/rcS.local.none"; fi
	fi
	sync
}

keep_originals() {
	# own/: the small originals that stay on the radio (rcS.local, kept at step 2; the three server settings,
	# config.json, a watchdog or SDL_image setting of the user's own); each written once, so a run again, and an install
	# after "Keep my apps and stations", keeps the first
	mkdir -p $OWN || fail "could not make $OWN"
	for n in $SERVER_SETTINGS; do
		[ -f $OWN/$n.lua ] && continue
		if [ -f $SETTINGS/$n.lua.pre-standalonebase ]; then keep_copy $SETTINGS/$n.lua.pre-standalonebase $OWN/$n.lua
		elif [ -f $SETTINGS/$n.lua ] && ! grep -q '127\.0\.0\.1' $SETTINGS/$n.lua; then keep_copy $SETTINGS/$n.lua $OWN/$n.lua
		fi
	done
	if [ ! -f $OWN/config.json ] && [ -f $SB/config.json ] && [ "`md5 $SB/config.json`" != "`want /etc/standalonebase/config.json`" ]; then
		keep_copy $SB/config.json $OWN/config.json
	fi
	for p in /etc/watchdog.conf /etc/squeezeplay/config; do
		n=`basename $p`
		[ -f $OWN/$n ] && continue
		[ -f $STORE$p ] || continue
		m=`md5 $R$p`
		stock=`awk -v p="$p" '$1 == "file" && $2 == p { print $4 }' "$SRCV"`
		case " `want $p` $stock $EARLIER_ETC " in *" $m "*) continue ;; esac
		keep_copy $R$p $OWN/$n
	done
	sync
}

pull_all() {
	# everything the install will remove or replace, copied once to the pull folder (the old applet tree's and
	# firmware folder's files are pulled when those are rebuilt)
	mkdir -p $PULL || fail "could not make $PULL"
	for p in `store_removals`; do pull /mnt/storage$p; done
	for p in $ETC_FILES /etc/standalonebase/jive_alsa.stock /etc/dev.tar /etc/dev.tar.before-sbdata; do
		[ -f $R$p ] || continue
		[ "`md5 $R$p`" = "`want $p`" ] && continue
		pull $p
	done
	# rcS.local as it was before step 2 put our block in (none kept: the install did not change it)
	[ ! -f $STATE/rcS.local.before ] || pull /etc/init.d/rcS.local $STATE/rcS.local.before
	[ -d $STORE/etc/uesrapps ] && pull /mnt/storage/etc/uesrapps
	[ -f $SETTINGS/SetupAppletInstaller.lua ] && pull /etc/squeezeplay/userpath/settings/SetupAppletInstaller.lua
	if [ -d $SVIEW/standalonebase ] && [ ! -L $SVIEW/standalonebase ]; then pull /mnt/storage/standalonebase; fi
	sync
}

tree_ok() {
	# the applet tree $1 is this package's, whole
	[ "`cat $1/.package 2>/dev/null`" = "`sed -n 1p "$SRCV"`" ] || return 1
	[ "`sed -n 1p $1/.firmware 2>/dev/null`" = "`fwline`" ] || return 1
	tl=`awk '$1 == "file" && $2 ~ "^/mnt/sbdata/applets/" { sub("^/mnt/sbdata/applets/", "", $2); print $3, $2 }' "$SRCV"`
	while read -r tm tr; do
		[ "`md5 "$1/$tr"`" = "$tm" ] || return 1
	done <<EOF
$tl
EOF
	return 0
}

trash() {
	# a folder that may be in use until the restart: the boot guard deletes the trash after the next start
	mkdir -p $TRASH && mv "$1" $TRASH/`basename "$1"`.$$ || fail "could not move $1 aside"
}

build_tree() {
	T=$VOL/applets
	# a swap that was cut off: the old tree back in its place
	if [ ! -d $T ] && [ -d $T.old ]; then mv $T.old $T || fail "could not put $T back"; fi
	if [ -d $T ] && tree_ok $T; then
		say "applet tree: in place"
		[ ! -d $T.old ] || trash $T.old
		return 0
	fi
	fw_image || fail "the running firmware's root image could not be read ($FWDEV)"
	FWAPPS=$FWMNT/usr/share/jive/applets
	rm -rf $T.new
	cp -a $FWAPPS $T.new || fail "could not copy the firmware's applets to the volume"
	[ "`find $FWAPPS -type f | wc -l`" = "`find $T.new -type f | wc -l`" ] || fail "the copy of the firmware's applets is not whole"
	ls $FWAPPS > $T.new/.stock || fail "could not write $T.new/.stock"
	fw_image_off
	# the old tree's applets that were its firmware's (.stock; in a tree of a package before 1.0.15, those of the firmware
	# the package was made from: VERSION, stock-applets): one that the radio's firmware no longer has goes with the old tree
	was=""
	if [ -f $T/.stock ]; then was=`cat $T/.stock`
	elif [ -d $T ] && [ "`sed -n 1p $T/.firmware 2>/dev/null`" = "$MADE" ]; then was=`sed -n 's/^stock-applets //p' "$SRCV"`
	fi
	was=" `echo $was` "
	# folders that are neither the firmware's nor this package's (the Toolkit's agent, the user's own) are carried over
	for from in $T $APPLETS; do
		[ -d $from ] || continue
		[ $from = $APPLETS ] && mounted_at $APPLETS && continue
		for d in $from/* $from/.[!.]*; do
			[ -d "$d" ] || continue
			n=`basename "$d"`
			[ -e "$T.new/$n" ] && continue
			case " $APPS " in *" $n "*) continue ;; esac
			if [ $from = $T ]; then
				case "$was" in *" $n "*) say "applet tree: $n is no longer in the firmware; left out"; continue ;; esac
			fi
			cp -a "$d" "$T.new/$n" || fail "could not carry $n over to the new applet tree"
			say "applet tree: kept $n"
		done
	done
	cp -a $STAGE/payload/mnt/sbdata/applets/* $T.new/ || fail "could not copy the package's applets"
	fwline > $T.new/.firmware || fail "could not write the firmware mark"
	sed -n 1p "$SRCV" > $T.new/.package || fail "could not write $T.new/.package"
	tree_ok $T.new || fail "the new applet tree does not match VERSION"
	if [ -d $T ]; then
		# the old tree's files that the new one does not have as they are: to the pull folder
		ol=`find $T -type f`
		while read -r f; do
			[ -n "$f" ] || continue
			r=${f#$T/}
			case $r in .package|.firmware|.stock) continue ;; esac
			same "$f" "$T.new/$r" || pull "/mnt/sbdata/applets/$r"
		done <<EOF
$ol
EOF
		mv $T $T.old || fail "could not move the old applet tree aside"
	fi
	mv $T.new $T || fail "could not move the new applet tree into place"
	receipt "tree /mnt/sbdata/applets `sed -n 1p $T/.firmware`"
	[ ! -d $T.old ] || trash $T.old
	say "applet tree: built (`find $T -type f | wc -l` files)"
	sync
}

place_firmware_files() {
	F=$VOL/firmware/$TAG
	S=$STAGE/payload/mnt/sbdata/firmware/$BTAG
	# what the boot guard lays over this radio's firmware: the package's list without the files left to the firmware
	binds=""
	for r in `cat $S/.binds`; do
		case " $SKIP " in *" $r "*) continue ;; esac
		binds="$binds $r"
	done
	if [ ! -d $F ] && [ -d $F.old ]; then mv $F.old $F || fail "could not put $F back"; fi
	ok=1
	[ "`cat $F/.package 2>/dev/null`" = "`sed -n 1p "$SRCV"`" ] || ok=""
	[ "`cat $F/.firmware 2>/dev/null`" = "`fwline`" ] || ok=""
	[ "`echo \`cat $F/.binds 2>/dev/null\``" = "`echo $binds`" ] || ok=""
	for r in `cat $S/.binds`; do same $F/$r $S/$r || ok=""; done
	if [ -z "$ok" ]; then
		rm -rf $F.new
		mkdir -p $VOL/firmware && cp -a $S $F.new || fail "could not copy the firmware files to the volume"
		for r in `cat $S/.binds`; do same $F.new/$r $S/$r || fail "$F.new/$r does not match the package"; done
		fwline > $F.new/.firmware || fail "could not write $F.new/.firmware"
		for r in $binds; do echo $r; done > $F.new/.binds || fail "could not write $F.new/.binds"
		sed -n 1p "$SRCV" > $F.new/.package || fail "could not write $F.new/.package"
		if [ -d $F ]; then
			ol=`find $F -type f`
			while read -r f; do
				[ -n "$f" ] || continue
				r=${f#$F/}
				same "$f" "$F.new/$r" || pull "/mnt/sbdata/firmware/$TAG/$r"
			done <<EOF
$ol
EOF
			mv $F $F.old || fail "could not move the old $F aside"
		fi
		mv $F.new $F || fail "could not move $F into place"
		receipt "firmware files /mnt/sbdata/firmware/$TAG"
	fi
	[ ! -d $F.old ] || trash $F.old
	# the folders of other builds: the applet tree is made for this firmware now, so a radio moved back to another build
	# gets its files from the install it needs there
	for d in $VOL/firmware/*; do
		[ "$d" != $F ] && [ -f $d/.binds ] && [ -f $d/.package ] || continue
		trash $d
	done
	mkdir -p $VOL/sdl_image || fail "could not make $VOL/sdl_image"
	for n in libSDL_image-1.2.so.0 libjpeg.so.8 libpng12.so.0; do
		same $VOL/sdl_image/$n $STAGE/payload/mnt/sbdata/sdl_image/$n && continue
		[ -f $VOL/sdl_image/$n ] && pull /mnt/sbdata/sdl_image/$n
		put $STAGE/payload/mnt/sbdata/sdl_image/$n $VOL/sdl_image/$n 755
	done
	sync
}

set_modes() {
	# the package's files on the volume take their modes from VERSION: 0644, and 0755 for the programs on its "exec"
	# lines, whatever modes they arrived with (a package unpacked on Windows keeps none)
	m67='
		index($2, "/mnt/sbdata/firmware/" b "/") == 1 { $2 = "/mnt/sbdata/firmware/" t substr($2, length("/mnt/sbdata/firmware/" b) + 1) }
		$1 == k && $2 ~ "^/mnt/sbdata/" { print r $2 }'
	m6=`awk -v k=file -v r="$R" -v b="$BTAG" -v t="$TAG" "$m67" "$SRCV"`
	m7=`awk -v k=exec -v r="$R" -v b="$BTAG" -v t="$TAG" "$m67" "$SRCV"`
	[ -n "$m6" ] && [ -n "$m7" ] || fail "VERSION lists no files or no programs for the apps volume"
	chmod 644 $m6 && chmod 755 $m7 || fail "could not set the modes of the package's files"
	sync
}

clear_store() {
	# the writable layer outside /etc: what the guard now lays over the firmware, the author's copies hidden under the
	# applet tree, a manual install's zlib (the link first, then the file); each is pulled first
	if [ -L $STORE/usr/lib/libz.so.1 ] || [ -f $STORE/usr/lib/libz.so.1 ]; then
		pull /mnt/storage/usr/lib/libz.so.1
		uncover /usr/lib/libz.so.1
	fi
	for p in `store_removals`; do
		pull /mnt/storage$p
		uncover $p
	done
	if [ -d $STORE/etc/uesrapps ]; then
		pull /mnt/storage/etc/uesrapps
		uncover /etc/uesrapps
	fi
	if [ -f $SB/jive_alsa.stock ]; then
		pull /etc/standalonebase/jive_alsa.stock
		rm -f $SB/jive_alsa.stock
		[ ! -f $SB/jive_alsa.stock ] || fail "could not remove $SB/jive_alsa.stock"
		receipt "removed /etc/standalonebase/jive_alsa.stock"
	fi
	sync
	# the zlib the radio starts with is the firmware's own again (the guard lays 1.4 over it at the next start)
	if [ -L $R/usr/lib/libz.so.1 ]; then
		z=`link_of $R/usr/lib/libz.so.1`
		[ "$z" = "$FWZ" ] || fail "/usr/lib/libz.so.1 points at $z after the writable layer was cleared"
	fi
	return 0
}

RCL_TEXT="the apps volume and the apps laid over the firmware at each start (see /etc/standaloneradioapps)"
RCL_LINE='[ -f /etc/standaloneradioapps/on ] && { /bin/sh /etc/standalonebase/storage-boot.sh || logger -t standalonebase-storage bootstrap_failed; }'

rcl_has() { [ -f $RCL ] && grep -q "^# >>> $MARK" $RCL; }

rcl_write() {
	# our block in place of the author's (# STANDALONEBASE-EXTENDED-STORAGE and its line) or of an earlier one of ours;
	# else after the first line when the file leaves early with exit or exec, else at the end; other lines kept
	made=""
	early=""
	if [ ! -f $RCL ]; then
		made=" (this file was made by the package)"
		echo "#!/bin/sh" > $RCL.base || fail "could not write $RCL"
	else
		cp $RCL $RCL.base || fail "could not write $RCL"
		grep -q "^# >>> $MARK (this file was made by the package)" $RCL && made=" (this file was made by the package)"
		if grep -q -E '^[[:space:]]*(exit|exec )' $RCL; then early=1; fi
	fi
	awk -v bopen="# >>> $MARK$made: $RCL_TEXT" -v bline="$RCL_LINE" -v bclose="# <<< $MARK" -v early="$early" '
		function block() { lines[++n] = bopen; lines[++n] = bline; lines[++n] = bclose; done = 1 }
		skip == 1 { skip = 0; if ($0 ~ /storage-boot\.sh/) next }
		inblock == 1 { if ($0 == bclose) inblock = 0; next }
		$0 == "# STANDALONEBASE-EXTENDED-STORAGE" { if (!done) block(); skip = 1; next }
		index($0, "# >>> Standalone Radio Apps") == 1 { if (!done) block(); inblock = 1; next }
		{ lines[++n] = $0; if (n == 1) first = 1 }
		END {
			for (i = 1; i <= n; i++) {
				print lines[i]
				if (i == 1 && first && early && !done) { print bopen; print bline; print bclose; done = 1 }
			}
			if (!done) { print bopen; print bline; print bclose }
		}
	' $RCL.base > $RCL.new || fail "could not write $RCL"
	rm -f $RCL.base
	chmod 755 $RCL.new
	if ! same $RCL.new $RCL; then
		# the file as it was before this install, for the pull folder (written once: a run again keeps the first)
		if [ -f $RCL ] && [ ! -f $STATE/rcS.local.before ]; then keep_copy $RCL $STATE/rcS.local.before; fi
		before=`md5 $RCL`
		mv $RCL.new $RCL || fail "could not write $RCL"
		receipt "put /etc/init.d/rcS.local ${before:--} `md5 $RCL`"
	else
		rm -f $RCL.new
	fi
	sync
	rcl_has || fail "could not write the package's block into $RCL"
}

rcl_remove() {
	rcl_has || return 0
	made=""
	grep -q "^# >>> $MARK (this file was made by the package)" $RCL && made=1
	sed '/^# >>> Standalone Radio Apps/,/^# <<< Standalone Radio Apps/d' $RCL > $RCL.new || fail "could not write $RCL"
	if [ -n "$made" ] && [ -z "`sed -e 1d -e '/^[[:space:]]*$/d' $RCL.new`" ]; then
		rm -f $RCL.new $RCL
	else
		chmod 755 $RCL.new
		mv $RCL.new $RCL || fail "could not write $RCL"
	fi
	sync
	if rcl_has; then fail "could not remove the package's block from $RCL"; fi
}

write_etc() {
	mkdir -p $SB $ETC/squeezeplay || fail "could not make $SB"
	for p in $ETC_FILES; do
		same $R$p $STAGE/payload$p && continue
		case $p in *.sh|*/sb-storage-helper) mode=755 ;; *) mode=644 ;; esac
		put $STAGE/payload$p $R$p $mode
	done
	# the Applet Installer offers nothing that would put the author's Base or Radio over ours
	f=$SETTINGS/SetupAppletInstaller.lua
	if [ -f $f ] && grep -q -E 'StandaloneBase|StandaloneRadio' $f; then
		sed -e 's/\["StandaloneBase"\]="[^"]*",//g' -e 's/\["StandaloneRadio"\]="[^"]*",//g' -e 's/StandaloneBase="[^"]*",//g' -e 's/StandaloneRadio="[^"]*",//g' $f > $f.new && mv $f.new $f || fail "could not write $f"
		receipt "changed /etc/squeezeplay/userpath/settings/SetupAppletInstaller.lua (StandaloneBase, StandaloneRadio taken out)"
	fi
	# Base keeps its settings in /mnt/storage/standalonebase: a link to /etc/standalonebase, so an update keeps them
	# (Base and its scripts use the path /mnt/storage/standalonebase as the radio shows it: SVIEW)
	if [ ! -L $SVIEW/standalonebase ] || [ "`link_of $SVIEW/standalonebase`" != /etc/standalonebase ]; then
		if [ -d $SVIEW/standalonebase ] && [ ! -L $SVIEW/standalonebase ]; then
			for f in $SVIEW/standalonebase/*; do
				[ -f "$f" ] && [ ! -e "$SB/`basename "$f"`" ] && cp "$f" "$SB/"
			done
		fi
		rm -rf $SVIEW/standalonebase && ln -s /etc/standalonebase $SVIEW/standalonebase || fail "could not link $SVIEW/standalonebase"
		receipt "link /mnt/storage/standalonebase -> /etc/standalonebase"
	fi
	# our block went in at step 2; written again only if something changed the file since
	rcl_write
	# /dev is rebuilt from /etc/dev.tar at each start: one saved before the volume existed has no file for it
	for p in /etc/dev.tar.before-sbdata /etc/dev.tar; do
		[ -f $R$p ] || continue
		if [ $p = /etc/dev.tar ] && tar -tf $R$p 2>/dev/null | grep -q "dev/ubi0_$VOL_ID\$"; then continue; fi
		pull $p
		uncover $p || rm -f $R$p
		[ ! -f $STORE$p ] || fail "could not remove $p"
	done
	sync
}

install_pkg() {
	[ -z "$ONRADIO" ] || stop "this is the copy of the installer kept on the radio; it serves --check and --uninstall. To install, run install.sh from the package folder"
	step "1 check"
	check
	TAG=`fwline | tr ' ' '_'`
	step "2 the package off while it changes"
	rm -f $FLAG
	[ ! -f $FLAG ] || fail "could not remove $FLAG"
	mkdir -p $STATE || fail "could not make $STATE"
	# our block, which starts the guard only with the switch, goes in now: a block without the switch (an earlier manual
	# install, the author's Base) would start the old guard over a half-changed radio after a power cut until step 10
	keep_rcl
	rcl_write
	step "3 apps volume ($VOLPLAN)"
	make_volume
	step "4 mount the apps volume"
	mount_volume
	make_room
	step "5 stage the package on the volume"
	stage
	step "6 keep the originals; copy what will be replaced to the pull folder"
	keep_originals
	pull_all
	step "7 applet tree"
	build_tree
	step "8 files laid over the firmware, SDL_image"
	place_firmware_files
	set_modes
	step "9 writable layer"
	clear_store
	step "10 /etc"
	write_etc
	step "11 receipt and switch"
	put $SRCV $HOME_DIR/VERSION 644
	put $STAGE/install.sh $HOME_DIR/install.sh 755
	# the firmware the apps are installed on: after a firmware update state.sh says that they wait for an install
	fwline > $HOME_DIR/firmware.new && mv $HOME_DIR/firmware.new $HOME_DIR/firmware || fail "could not write $HOME_DIR/firmware"
	# this package's own description, over any earlier one; none kept from an earlier package when this one has none
	for n in package.ini state.sh; do
		if [ -f $STAGE/$n ]; then
			put $STAGE/$n $HOME_DIR/$n 644
		else
			rm -f $HOME_DIR/$n
			[ ! -e $HOME_DIR/$n ] || fail "could not remove $HOME_DIR/$n"
		fi
	done
	cat $HOME_DIR/receipt $HOME_DIR/receipt.new 2>/dev/null | awk '!seen[$0]++' > $HOME_DIR/receipt.tmp && mv $HOME_DIR/receipt.tmp $HOME_DIR/receipt && rm -f $HOME_DIR/receipt.new || fail "could not write the receipt"
	rm -f $SB/boot-unfinished $SB/jive_alsa.off $VOL/sdl_image/.starts
	rm -rf $STATE
	touch $FLAG
	sync
	[ -f $FLAG ] || fail "could not write $FLAG"
	step "12 tidy"
	rm -rf $STAGE
	[ ! -f $PULL/SUMS ] || echo "KEEP ${PULL#$R}"
	[ ! -f $PULL/SUMS ] || say "the files removed or replaced are in /mnt/sbdata/.standaloneradioapps-pull (`wc -l < $PULL/SUMS` entries, list SUMS): copy them to the computer, then delete the folder"
	say "installed and checked: `sed -n 1p $HOME_DIR/VERSION`; it starts at the next restart"
}

# ---- remove --------------------------------------------------------------------------------------------------

strip_server() {
	# the music-server entries Base wrote (127.0.0.1) taken out of a settings file, so the radio asks as a stock one does
	sed -e 's/serverInit={[^}]*},//g' -e 's/serverName="[^"]*",//g' -e 's/serverUuid="[^"]*",//g' -e 's/\["127\.0\.0\.1"\]="127\.0\.0\.1",//g' "$1" > "$1.new" && mv "$1.new" "$1"
}

saver_off() {
	# The package Weather, which does not run without the apps, chosen as screen saver: the radio's own ones again.
	# Without them a radio that is switched off shows no clock.
	f=$SETTINGS/ScreenSavers.lua
	[ -f $f ] && grep -q '"Weather:' $f || return 0
	sed -e 's/whenOff="Weather:[^"]*"/whenOff="Clock:openDetailedClockBlack"/' -e 's/whenStopped="Weather:[^"]*"/whenStopped="false:false"/' \
		-e 's/whenPlaying="Weather:[^"]*"/whenPlaying="NowPlaying:openScreensaver"/' $f > $f.new && mv $f.new $f || fail "could not change $f"
}

remove_settings() {
	# "Remove everything": the apps' settings, sign-ins and caches; the three server settings as they were before
	# (the kept original, else Base's own .pre-standalonebase copy, else with the server entries taken out). Run
	# again in the second part, because the interface may write its settings once more when it stops.
	saver_off
	# station lists and logos that packages before 1.0.22 kept among the settings (up to several MB): not copied, the
	# copies may go to the RAM disk
	rm -rf $R/etc/squeezeplay/userpath/StandaloneRadio/cache
	for n in $APP_SETTINGS; do
		for p in /etc/squeezeplay/userpath/settings/$n.lua /etc/squeezeplay/userpath/$n; do
			[ -e $R$p ] || continue
			pull $p
			rm -rf $R$p
			[ ! -e $R$p ] || fail "could not remove $p"
		done
	done
	for n in $SERVER_SETTINGS; do
		f=$SETTINGS/$n.lua
		pre=$f.pre-standalonebase
		if [ -f $pre ]; then
			pull ${pre#$R}
			[ -f $OWN/$n.lua ] || { mkdir -p $OWN && cp $pre $OWN/$n.lua; } || fail "could not keep $pre"
			rm -f $pre
		fi
		[ -f $f ] && grep -q '127\.0\.0\.1' $f || continue
		pull ${f#$R}
		if [ -f $OWN/$n.lua ]; then
			put $OWN/$n.lua $f 644
		else
			strip_server $f || fail "could not change $f"
		fi
	done
	sync
}

remove_volume() {
	# only the volume named sbdata, and only when nothing is mounted from it
	read_ubi
	find_volume
	if [ "`vol_field $VOL_ID 4`" = $VOL_NAME ]; then
		have=`vol_field $VOL_ID 2`
		[ "`cat $SYSV/name 2>/dev/null`" = $VOL_NAME ] || fail "the apps volume's name does not read $VOL_NAME"
		ubirmvol /dev/ubi0 -n $VOL_ID || fail "ubirmvol did not remove the apps volume"
		read_ubi
		[ -z "`vol_field $VOL_ID 4`" ] || fail "the apps volume is still there after ubirmvol"
		say "the apps volume is removed ($have blocks back to free flash)"
	fi
	# the next start rebuilds /dev without the volume's file
	if [ -f $R/etc/dev.tar ]; then uncover /etc/dev.tar || rm -f $R/etc/dev.tar; fi
	sync
}

unmount_all() {
	# the file binds, the applet tree, the volume; 0 when nothing of the volume is mounted any more
	ub=""
	for f in $VOL/firmware/*/.binds; do
		[ -f "$f" ] || continue
		for r in `cat "$f"`; do
			if mounted_at $R/$r; then umount $R/$r 2>/dev/null || ub=1; fi
		done
	done
	if volume_at $APPLETS; then umount $APPLETS 2>/dev/null || ub=1; fi
	if volume_at $VOL; then umount $VOL 2>/dev/null || ub=1; fi
	[ -z "$ub" ] && ! volume_anywhere
}

kept_only() {
	# what "Keep my apps and stations" leaves of the package's folder: own/ alone, and no block in rcS.local
	[ -d $OWN ] && [ -z "`ls -A $HOME_DIR | grep -v '^own$'`" ] && ! rcl_has
}

etc_off() {
	# the guard and its helpers out of /etc; the watchdog and SDL_image start settings back to the user's own or stock
	for p in /etc/standalonebase/storage-boot.sh /etc/standalonebase/storage-rebase.sh /etc/standalonebase/sb-storage-helper /etc/standalonebase/jive_alsa.off /etc/standalonebase/boot-unfinished; do
		[ -f $R$p ] || continue
		uncover $p || rm -f $R$p
		[ ! -f $R$p ] || fail "could not remove $p"
	done
	for p in /etc/watchdog.conf /etc/squeezeplay/config; do
		n=`basename $p`
		if [ -f $OWN/$n ]; then
			same $OWN/$n $R$p || put $OWN/$n $R$p 644
		elif [ -f $STORE$p ]; then
			uncover $p
		fi
	done
}

uninstall_pkg() {
	[ "`id -u`" = "0" ] || stop "run as root"
	if [ ! -d $HOME_DIR ] && ! rcl_has; then
		say "Standalone Radio Apps is not installed; nothing to remove"
		exit 0
	fi
	# after "Keep my apps and stations" only own/ is left: "Remove everything" still removes the kept volume and data and
	# puts the music-server settings back from own/; the /etc files were dealt with by that Remove and are left alone
	KEPT=""
	if kept_only; then
		[ -z "$KEEPVOL" ] || { say "Standalone Radio Apps is not installed (an earlier Remove kept the apps volume and the originals in ${OWN#$R}); nothing to remove"; exit 0; }
		KEPT=1
	fi
	# the copies for the computer go on the volume while it is mounted, except in the second part of "Remove everything",
	# which removes the volume: they go to the RAM disk there (only the settings, a few KB)
	if volume_at $VOL && [ ! -f $HOME_DIR/remove-volume ]; then PULL=$VOL/.standaloneradioapps-pull; else PULL=$R/tmp/standaloneradioapps-pull; fi
	if [ -f $HOME_DIR/remove-volume ]; then
		step "second part: settings again, then the apps volume"
		mkdir -p $PULL || fail "could not make $PULL"
		remove_settings
		unmount_all || { echo "RESTART: the apps volume is still in use; restart the radio, then run the same command again"; exit 4; }
		remove_volume
		rm -rf $HOME_DIR
		[ ! -e $HOME_DIR ] || fail "could not remove $HOME_DIR"
		[ ! -f $PULL/SUMS ] || echo "KEEP ${PULL#$R}"
		[ ! -f $PULL/SUMS ] || say "the files removed are in ${PULL#$R} (list SUMS): copy them to the computer, then delete the folder"
		say "removed: Standalone Radio Apps and the apps volume; restart the radio"
		exit 0
	fi
	step "1 check"
	if [ -f $HOME_DIR/receipt ]; then
		for p in /etc/watchdog.conf /etc/squeezeplay/config; do
			[ -f $R$p ] || continue
			had=`awk -v p="$p" '$1 == "put" && $2 == p { m = $4 } END { print m }' $HOME_DIR/receipt`
			[ -z "$had" ] || [ "`md5 $R$p`" = "$had" ] || [ -n "$FORCE" ] || stop "$p was installed by this package and has been changed since (md5 `md5 $R$p`). Run with --force to remove it"
		done
	fi
	step "2 the package off"
	rm -f $FLAG
	[ ! -f $FLAG ] || fail "could not remove $FLAG"
	rcl_remove
	mkdir -p $PULL || fail "could not make $PULL"
	[ ! -d $OWN ] || pull /etc/standaloneradioapps/own
	step "3 /etc"
	if [ -n "$KEPT" ]; then say "done by the earlier Remove"; else etc_off; fi
	saver_off
	if [ -z "$KEEPVOL" ]; then
		step "4 settings, sign-ins, caches, Standalone Base's data"
		remove_settings
		if [ -d $SB ]; then pull /etc/standalonebase; rm -rf $SB; [ ! -e $SB ] || fail "could not remove $SB"; fi
		if [ -L $SVIEW/standalonebase ] || [ -e $SVIEW/standalonebase ]; then rm -rf $SVIEW/standalonebase || fail "could not remove $SVIEW/standalonebase"; fi
		sync
		step "5 the apps volume"
		if [ -f $PULL/SUMS ] && [ "${PULL#$VOL/}" != "$PULL" ]; then
			# the copies for the computer are on the volume: it is removed only after they are taken off it, in the
			# second part after a restart (removed now, they would go with it)
			: > $HOME_DIR/remove-volume || fail "could not write $HOME_DIR/remove-volume"
			sync
			echo "KEEP ${PULL#$R}"
			say "the files removed are in ${PULL#$R} (list SUMS): copy them to the computer before the restart"
			echo "RESTART: the package is off; restart the radio, then run the same command again to remove the apps volume"
			exit 4
		elif unmount_all; then
			remove_volume
		else
			: > $HOME_DIR/remove-volume || fail "could not write $HOME_DIR/remove-volume"
			sync
			[ ! -f $PULL/SUMS ] || echo "KEEP ${PULL#$R}"
			[ ! -f $PULL/SUMS ] || say "the files removed are in ${PULL#$R} (list SUMS): copy them to the computer before the restart"
			echo "RESTART: the package is off; restart the radio, then run the same command again to remove the apps volume"
			exit 4
		fi
	fi
	step "6 the package's folder"
	if [ -n "$KEEPVOL" ] && [ -d $OWN ]; then
		# "Keep my apps and stations" leaves own/: a later "Remove everything", from any computer, still puts the
		# originals back, and a later install keeps them as the first ones
		for f in $HOME_DIR/* $HOME_DIR/.[!.]*; do
			[ -e "$f" ] || [ -L "$f" ] || continue
			[ "$f" = "$OWN" ] || rm -rf "$f"
		done
		sync
		[ -z "`ls -A $HOME_DIR | grep -v '^own$'`" ] || fail "could not empty $HOME_DIR"
	else
		rm -rf $HOME_DIR
		sync
		[ ! -e $HOME_DIR ] || fail "could not remove $HOME_DIR"
	fi
	[ ! -f $PULL/SUMS ] || echo "KEEP ${PULL#$R}"
	[ ! -f $PULL/SUMS ] || say "the files removed are in ${PULL#$R} (list SUMS): copy them to the computer, then delete the folder"
	if [ -n "$KEEPVOL" ]; then
		say "removed: Standalone Radio Apps; the apps volume, your apps, stations and settings stay for a later install (and the originals in ${OWN#$R}); restart the radio"
	else
		say "removed: Standalone Radio Apps and the apps volume; restart the radio"
	fi
}

MODE=install
for a in "$@"; do
	case "$a" in
		--check) [ $MODE = install ] || usage; MODE=check ;;
		--uninstall) [ $MODE = install ] || usage; MODE=uninstall ;;
		--keep-volume) KEEPVOL=1 ;;
		--force) FORCE=1 ;;
		--accept-bad-blocks) ACCEPTBAD=1 ;;
		*) usage ;;
	esac
done
[ -z "$KEEPVOL" ] || [ $MODE = uninstall ] || usage
[ -z "$ACCEPTBAD" ] || [ $MODE != uninstall ] || usage
# the writable layer itself (open_store), let go of on every way out
trap close_store EXIT
open_store
case $MODE in
	check) if [ -n "$ONRADIO" ]; then check_installed; else check; fi ;;
	uninstall) uninstall_pkg ;;
	*) install_pkg ;;
esac
exit 0
