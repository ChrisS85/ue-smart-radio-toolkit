#!/bin/sh
# stand_in.sh - for the tests alone: a folder that stands for a radio with the Apps package, and the commands of radio.sh run in it, under this computer's shell or the radio's own BusyBox. Usage: sh stand_in.sh <verb> <work folder> <the radio's BusyBox, or empty> [arguments]
# <work folder>/r is the radio's /. Its apps volume is r/mnt/sbdata; while it is not mounted its files lie in <work folder>/volume.
# The apps laid over the firmware's are a link: r/usr/share/jive/applets goes to the volume, or to <work folder>/firmware.
# With a number in <work folder>/kill_at each change on the disk is counted (a file written, in halves; a rename; a deletion), and
# everything is killed before the change of that number, as when the power goes.
# A line in <work folder>/fail, a command and a part of its arguments: that command fails once (in "fails": each time), as when the flash is full or faulty.
# On a volume mounted read only nothing in it can be changed. With <work folder>/count the names of the programs are kept in it.
PATH=/usr/bin:/bin
v=$1; W=$2; BBX=$3
shift 3
R=$W/r; V=$R/mnt/sbdata; U=$R/usr/share/jive/applets

stub() { printf '#!/bin/sh\n%s\n' "$2" > $W/bin/$1; }
app() { mkdir -p $1/$2; echo "of the radio" > $1/$2/$2$3.lua; }
mount_volume() { rm -f $W/ro; [ $1 = rw ] || : > $W/ro; rmdir $V; mv $W/volume $V; echo "ubi0:sbdata $V ubifs $1 0 0" >> $R/proc/mounts; }
umount_volume() { rm -f $W/ro; mv $V $W/volume; mkdir $V; grep -v " $V " $R/proc/mounts > $W/m; cp $W/m $R/proc/mounts; rm -f $W/m; }
use() { rm -f $U; ln -s $1 $U; }

case $v in
make)
	rm -rf $W
	mkdir -p $W/bin $W/bb $W/firmware $W/volume/applets $R/proc/sys/kernel/random $R/etc/standaloneradioapps $R/sys/class/net/eth1 $R/sys/class/bdi/ubifs_0_2 $R/sys/class/ubi/ubi0_5 $R/mnt/sbdata $R/mnt/storage $R/usr/share/jive $R/var/run $R/tmp
	echo 00:04:20:AA:BB:CC > $R/sys/class/net/eth1/address
	echo "500.10 20.00" > $R/proc/uptime
	echo b1 > $R/proc/sys/kernel/random/boot_id
	echo "9.0.2 r17164" > $R/etc/squeezeos.version
	echo sbdata > $R/sys/class/ubi/ubi0_5/name
	echo "rootfs / rootfs rw 0 0" > $R/proc/mounts
	echo 40000 > $W/free
	printf 'Standalone Radio Apps 1.0.21 for 9.0.2 r17160: Base 0.1.38\nfile /etc/watchdog.conf 00 -\nfile /mnt/sbdata/applets/AirPlay/AirPlayMeta.lua 00 -\nfile /mnt/sbdata/applets/AirPlay/a/b.png 00 -\nfile /mnt/sbdata/applets/StandaloneBase/x.lua 00 -\n' > $R/etc/standaloneradioapps/VERSION
	: > $R/etc/standaloneradioapps/on
	echo 1 > $R/var/run/squeezeplay.pid
	app $W/firmware Clock Meta; app $W/firmware Squeezebox Applet
	A=$W/volume/applets
	app $A Clock Meta; app $A Squeezebox Applet; app $A AirPlay Meta; app $A StandaloneBase Meta; app $A ToolkitAgent Meta
	printf 'Clock\nSqueezebox\n' > $A/.stock
	echo "9.0.2 r17164" > $A/.firmware
	sed -n 1p $R/etc/standaloneradioapps/VERSION > $A/.package
	mount_volume rw; use $V/applets

	# what a radio has and this folder needs in its own way
	cat > $W/bin/lib <<-'EOF'
	PATH=/usr/bin:/bin
	stop=`cat $W/kill_at 2>/dev/null`
	step() {
		n=`cat $W/ops 2>/dev/null`; n=$((${n:-0} + 1)); echo $n > $W/ops; echo "$n $*" >> $W/ops.log
		[ $n != $stop ] || { : > $W/killed; kill -KILL 0; }
	}
	me=${0##*/}
	[ ! -e $W/count ] || echo $me >> $W/count
	case $me in mv|mkdir|rm|rmdir|chmod|tar)
		if [ -e $W/ro ]; then
			case `pwd -P` in $W/r/mnt/sbdata*) echo "$me: Read-only file system" >&2; exit 1 ;; esac
		fi
		for f in fail fails; do
			[ -e $W/$f ] && read -r cmd part < $W/$f && [ $cmd = $me ] || continue
			case "$*" in *"$part"*) ;; *) continue ;; esac
			[ $f = fails ] || rm $W/fail
			# the other files of an rm are deleted all the same
			[ $me != rm ] || for a in "$@"; do case $a in -*|*"$part"*) ;; *) rm -f "$a" ;; esac; done
			echo "$me: I/O error" >&2
			exit 1
		done ;;
	esac
	EOF
	stub sync 'exit 0'
	stub df '. $W/bin/lib; printf "Filesystem 1K-blocks Used Available Use%% Mounted on\nubi0:sbdata 60000 20000 %s 33%% x\n" `cat $W/free`'
	stub mount '. $W/bin/lib; echo "mount $*" >> $W/calls; [ ! -e $W/no_mount ] || exit 1; exec sh $W.sh mounted $W "$BBX" "$@"'
	stub umount '. $W/bin/lib; echo "umount $*" >> $W/calls; exec sh $W.sh unmounted $W "$BBX"'
	stub mv '. $W/bin/lib; [ -z "$stop" ] || step mv "$@"; exec $BBX mv "$@"'
	stub chmod '. $W/bin/lib; [ -z "$stop" ] || step chmod "$1"; exec $BBX chmod "$@"'
	stub mkdir '. $W/bin/lib; [ -z "$stop" ] || step mkdir "$@"; exec $BBX mkdir "$@"'
	stub rmdir '. $W/bin/lib; [ -z "$stop" ] || [ ! -d "$1" ] || step rmdir "$@"; exec $BBX rmdir "$@"'
	stub rm '. $W/bin/lib
	[ -n "$stop" ] || exec $BBX rm "$@"
	r=; for a in "$@"; do case $a in -rf) r=1 ;; -*) ;; *)
		if [ -n "$r" ] && [ -d "$a" ]; then
			find "$a" -depth | while IFS= read -r x; do step rm "$x"; if [ -d "$x" ] && [ ! -L "$x" ]; then rmdir "$x"; else rm -f "$x"; fi; done
		elif [ -e "$a" ] || [ -L "$a" ]; then step rm "$a"; $BBX rm -f "$a"; fi ;;
	esac; done'
	# file by file and each in halves, as a copy that breaks off leaves them
	stub tar '. $W/bin/lib
	[ -n "$stop" ] || exec $BBX tar "$@"
	rm -rf $W/x; mkdir $W/x; cat > $W/x.tar; $BBX tar -x -f $W/x.tar -C $W/x
	$BBX tar -t -f $W/x.tar | while IFS= read -r f; do case $f in */) ;; *)
		step half "$f"; mkdir -p "`dirname "$f"`"; s=`wc -c < "$W/x/$f"`; head -c $((s / 2)) "$W/x/$f" > "$f"
		step whole "$f"; cat "$W/x/$f" > "$f" ;;
	esac; done; rm -rf $W/x $W/x.tar'
	for a in `[ -z "$BBX" ] || $BBX --list`; do printf '#!/bin/sh\nexec %s %s "$@"\n' "$BBX" "$a" > "$W/bb/$a"; done
	find $W/bin $W/bb -type f -exec chmod 755 {} +
	;;
mounted)
	case "$*" in "-t ubifs -o ro ubi0:sbdata $V") mount_volume ro ;; "-t ubifs -o rw ubi0:sbdata $V") mount_volume rw ;;
		"-t ubifs -o remount,rw ubi0:sbdata $V") sed "s# $V ubifs ro # $V ubifs rw #" $R/proc/mounts > $W/m; cp $W/m $R/proc/mounts; rm -f $W/m $W/ro ;;
		*) exit 2 ;; esac ;;
unmounted) umount_volume ;;
# the radio as it was kept under a name, and keeping it
keep) rm -rf $W/kept_$1; mkdir $W/kept_$1; cp -a $W/r $W/kept_$1/r; [ ! -d $W/volume ] || cp -a $W/volume $W/kept_$1/volume ;;
fresh) rm -rf $W/r $W/volume $W/ops $W/ops.log $W/kill_at $W/killed $W/calls $W/no_mount $W/ro $W/fail $W/fails $W/count; cp -a $W/kept_$1/r $W/r; [ ! -d $W/kept_$1/volume ] || cp -a $W/kept_$1/volume $W/volume ;;
# each change is counted from now on, and everything ends before the one of that number (0: none)
arm) rm -f $W/ops $W/ops.log $W/killed; echo $1 > $W/kill_at ;;
disarm) cat $W/ops 2>/dev/null; rm -f $W/kill_at ;;
# a start of the radio: "quiet" is the boot guard's, with the firmware's own applets and the volume not mounted; "early" has not got
# as far as the volume; the interface runs at the end of the others
start)
	rm -rf $R/tmp; mkdir $R/tmp
	n=`cat $R/proc/sys/kernel/random/boot_id`; echo b$((${n#b} + 1)) > $R/proc/sys/kernel/random/boot_id
	echo "${2:-500}.10 20.00" > $R/proc/uptime
	rm -f $R/var/run/squeezeplay.pid
	grep -q " $V " $R/proc/mounts && umount_volume
	use $W/firmware
	case $1 in
		early) exit 0 ;;
		quiet) ;;
		*) mount_volume rw; use $V/applets ;;
	esac
	echo 1 > $R/var/run/squeezeplay.pid ;;
# the volume and the interface come after $1 seconds; now
# (in a session of its own, and with the time to get there: WSL ends what a call of it leaves behind)
later) setsid sh $W.sh coming $W "$BBX" $1 > /dev/null 2>&1 < /dev/null & sleep 0.3 ;;
coming) sleep $1; mount_volume rw; use $V/applets; sleep 1; echo 1 > $R/var/run/squeezeplay.pid ;;
arrive) mount_volume rw; use $V/applets; echo 1 > $R/var/run/squeezeplay.pid ;;
# a command as the Toolkit sends it: with the stand-ins first on the path, then the radio's own programs
run)
	SH=sh; [ -z "$BBX" ] || SH="$BBX ash"
	export W BBX
	PATH=$W/bin:$W/bb:/usr/bin:/bin /usr/bin/setsid -w $SH -c "$1"
	c=$?
	[ ! -e $W/killed ] || { rm -f $W/killed; exit 200; }
	exit $c ;;
# every file the interface sees in the applets folder, one line each: its path, "=", the first of its content; and the
# folders that begin with a dot
show)
	cd $U/ && find . -type d -path './.*' -prune -print -o -type f -print | sort | while IFS= read -r f; do
		case ${f#./} in Clock/*|Squeezebox/*|AirPlay/*|StandaloneBase/*|ToolkitAgent/*|.stock|.firmware|.package) continue ;; esac
		[ ! -d "$f" ] || { find "$f"; continue; }
		echo "${f#./}=`head -c 60 "$f" | tr '\n' ' ' | sed 's/ *$//'`"
	done ;;
do) eval "$1"; [ -z "$!" ] || sleep 0.3; exit 0 ;;
esac
