# radio.sh - the Toolkit's fixed commands for the packages of other makers on a radio: what is there, the copy, the change of version, Remove, and the end of whatever a cut-off left. Nothing of a package runs here.
# Sent whole, with the call behind it: sh -s uesr-3rd <command> <arguments> (this file on standard input), or from a file.
# The Toolkit puts two lines before it: R, a test's folder that stands for the radio's / (empty on a radio), and HW, the
# radio's hardware address (empty: not looked at).
#
# In the applets folder an app is <Name>, which the interface loads. Beside it, passed over because of the dot:
#   .<Name>.new   a version being copied      .<Name>.old   the version it replaced      .<Name>.gone   a Remove's
# <Name>/.receipt has package.ini and files: a line "md5 size mode path" for each file, "end" as the last one. It is given
# its name after the md5 check, so a folder with a whole receipt is a whole app. Each step below can be the last one:
# the radio then loads the old version, the new one or neither, and settle goes on from there.
# Exits: 0 done, 4 the copy broke off, 5 it differs, 6 the folder is somebody else's, 7 the apps volume is not in use,
# 8 an installer runs, 9 another radio.

umask 022
V=$R/mnt/sbdata
A=$V/applets
U=$R/usr/share/jive/applets
L=$R/mnt/storage/usr/share/jive/applets
H=$R/etc/standaloneradioapps
I=$R/var/run/squeezeplay.pid
T=$R/tmp/uesr_toolkit
P=$R/tmp/uesr_3rd.pid
WAITS=$R/tmp/uesr_3rd.waits
ON=

mounted() { grep -q " $V " $R/proc/mounts; }
writable() { grep -q " $V [a-z]* rw" $R/proc/mounts; }
up() { cut -d. -f1 $R/proc/uptime; }
installer() { [ -s $T/pid ] && [ ! -s $T/rc ] && kill -0 `cat $T/pid` 2>/dev/null; }
# Another command of this file: P has its number, its group and the uptime it began at. After 900 seconds, the longest the
# Toolkit waits for one, it only waits for a computer that went away. (apps.rs, running, asks the same.)
working() {
	[ -s $P ] && read o g t < $P && kill -0 $o 2>/dev/null || return 1
	tr '\0' ' ' < /proc/$o/cmdline | grep -q uesr-3rd && [ $((`up` - ${t:-0})) -lt 900 ]
}

# Ends the command of this file with the number $1 in the group $2, unless it is over.
ended() {
	[ -r "/proc/$1/cmdline" ] && tr '\0' ' ' < /proc/$1/cmdline | grep -q uesr-3rd || return 0
	[ "$2" = "$own" ] || kill -TERM -$2 2>/dev/null
	kill -TERM $1 2>/dev/null
	w=0
	while kill -0 $1 2>/dev/null && [ $w -lt 10 ]; do sleep 1; w=$((w + 1)); done
}

# the radio asked for, and no other work on it. A command of this file whose connection was lost can still wait for the
# rest of a copy: it is ended, since every step can be the last. Of two that come at the same moment one makes the link.
alone() {
	[ -z "$HW" ] || [ "`tr A-F a-f < $R/sys/class/net/eth1/address`" = $HW ] || exit 9
	installer && exit 8
	own=`cut -d' ' -f5 /proc/$$/stat`
	mkdir -p $R/tmp
	echo $$ $own `up` > $P.$$
	n=0
	until ln $P.$$ $P 2>/dev/null; do
		n=$((n + 1))
		[ $n -lt 20 ] || { mv -f $P.$$ $P; break; }
		ended `cat $P 2>/dev/null`
		mv $P $P.$$.old 2>/dev/null || continue
		# the same one, or one that came in between
		ended `cat $P.$$.old`
		rm -f $P.$$.old
	done
	rm -f $P.$$
	trap "grep -q '^$$ ' $P 2>/dev/null && rm -f $P" 0
}

# The start of the radio mounts the apps volume, or goes on without it, before it starts the interface: waits for that, at
# most $1 seconds. With $2 the mounted volume is enough.
started() {
	n=0
	while [ -e $H/on ] && [ ! -s $I ] && [ $n -lt $1 ]; do
		[ -n "$2" ] && mounted && return
		sleep 1
		n=$((n + 1))
	done
}

# The apps volume. Where this start went on without it (the boot guard's start with the firmware's own applets, a firmware
# just updated) it is mounted here ($1: ro or rw) and taken off again by off, only on firmware whose driver may do that.
volume() {
	if mounted; then
		# read only: by hand, or by a reading that is at work or was cut off
		[ $1 = ro ] || writable || mount -t ubifs -o remount,rw ubi0:sbdata $V 2>/dev/null
		[ $1 = ro ] || writable
		return
	fi
	[ -e $H/on ] && [ -s $I ] && [ -d $R/sys/class/bdi/ubifs_0_2 ] || return 1
	cat $R/sys/class/ubi/ubi0_*/name 2>/dev/null | grep -q '^sbdata$' || return 1
	mkdir -p $V && mount -t ubifs -o $1 ubi0:sbdata $V 2>/dev/null || return 1
	ON=1
}
off() {
	cd /
	sync
	[ -z "$ON" ] || umount $V
}

whole() { [ -f $1/.receipt/files ] && [ "`sed -n '$p' $1/.receipt/files 2>/dev/null`" = end ]; }
paths() { sed '$d' $1 | cut -d' ' -f4 | grep '^[A-Za-z0-9_]' | grep -v '/\.'; }

# Whether every file in folder $1 has the md5 that list $2 gives it.
agrees() {
	want=`sed '$d' $2 | cut -d' ' -f1,4 | sed 's/ /  /'`
	[ "`paths $2 | ( cd $1 && xargs -r md5sum 2>/dev/null )`" = "$want" ]
}

# Deletes what the receipt of folder $1 names, and the receipt last. What stays, nobody installed. The receipt stays, and the
# answer is 1, as long as one of its files does.
listed() {
	if whole $1 && ! paths $1/.receipt/files | ( cd $1 && xargs -r rm -f ); then
		for x in `paths $1/.receipt/files`; do
			[ ! -f $1/$x ] && [ ! -L $1/$x ] || return 1
		done
	fi
	rm -f $1/.receipt/package.ini $1/.receipt/files.new
	rm -f $1/.receipt/files
	rmdir $1/.receipt 2>/dev/null
	[ ! -f $1/.receipt/files ]
}

# Empties folder $1 and removes it: each file goes to its place below $2, unless something is there already. A folder that $2
# does not have goes in one piece, without the empty folders in it. What cannot be moved stays where it is.
empty() {
	local x y
	[ -d "$2" ] || mkdir -p "$2" || return 1
	for x in "$1"/* "$1"/.[!.]* "$1"/..?*; do
		y=$2/${x##*/}
		[ ! -d "$x" ] || [ -L "$x" ] || prune "$x"
		if [ ! -e "$x" ] && [ ! -L "$x" ]; then :
		elif [ ! -e "$y" ] && [ ! -L "$y" ]; then mv "$x" "$y"
		elif [ -d "$x" ] && [ ! -L "$x" ] && [ -d "$y" ]; then empty "$x" "$y"
		else rm -rf "$x"; fi
	done
	rmdir "$1"
}

# Removes the empty folders in $1, and $1 when nothing is left in it.
prune() {
	local x
	for x in "$1"/* "$1"/.[!.]* "$1"/..?*; do
		[ ! -d "$x" ] || [ -L "$x" ] || prune "$x"
	done
	rmdir "$1" 2>/dev/null
}

# Ends what a cut-off left of app $1, in the applets folder this runs in; 1 when something of it is still there.
settle() {
	if [ -d .$1.old ] && [ ! -d $1 ] && [ ! -d .$1.gone ]; then
		# cut between the two renames of an update
		if whole .$1.new; then mv .$1.new $1; else mv .$1.old $1; fi || return 1
	fi
	if [ -d .$1.new ]; then
		rm -f .$1.new/.receipt/files
		rm -rf .$1.new
	fi
	if [ -d .$1.old ]; then
		listed .$1.old || return 1
		if [ -d $1 ]; then empty .$1.old $1; else empty .$1.old .$1.gone; fi
	fi
	if [ -d .$1.gone ]; then
		listed .$1.gone || return 1
		prune .$1.gone
		# files that nobody installed: the folder has its name back, without its Meta file it is not loaded
		if [ ! -d .$1.gone ]; then :
		elif [ -d $1 ]; then empty .$1.gone $1
		else mv .$1.gone $1; fi
	fi
	[ ! -d .$1.new ] && [ ! -d .$1.old ] && [ ! -d .$1.gone ]
}

# One less in the file $2, once in a start of the radio ($1: a name for that).
one_less() {
	[ ! -e $R/tmp/uesr_3rd.$1 ] || return 0
	: > $R/tmp/uesr_3rd.$1
	c=`sed -n 1p $2 2>/dev/null`
	case $c in ''|*[!0-9]*) return 0 ;; esac
	if [ $c -gt 1 ]; then echo $((c - 1)) > $2; else rm -f $2; fi
}

# The two counts of starts that ended early: the boot guard's (storage-boot.sh; at 3 the next start has the firmware's applets
# alone) and the picture library's (/etc/squeezeplay/config; at 2 the firmware's is used). The radio sets them back once a
# start has lived 120 seconds with the apps. $1 is restart when the Toolkit ends this start itself, else stays: then the boot
# guard's is the radio's own matter. Only one start is taken back: those that ended by themselves still count, so a radio that
# hangs comes to its quiet start all the same, and the package's library is tried again once.
counts() {
	[ $1 != restart ] || one_less guard $R/etc/standalonebase/boot-unfinished
	one_less pictures $V/sdl_image/.starts
}

# finish [restart|stays]: ends every cut-off, app by app; with a word, what follows for this start (counts).
finish() {
	alone
	volume rw || exit 7
	for d in $A $L; do
		cd $d 2>/dev/null || continue
		for x in .*.new .*.old .*.gone; do
			[ -d "$x" ] || continue
			x=${x#.}
			case ${x%.*} in *[!A-Za-z0-9]*) continue ;; esac
			settle ${x%.*}
		done
	done
	[ -z "$1" ] || counts $1
	off
	exit 0
}

# take <Name>: a tar file on standard input goes into .<Name>.new. Nothing of the working app is touched.
take() {
	alone
	[ $A -ef $U ] && cd $A || exit 7
	settle $1 && mkdir .$1.new && cd .$1.new && tar -x -f - || exit 4
	exit 0
}

# place <Name> <md5 of the list>: the copy is compared with the list, gets its modes and its receipt, and changes places
# with the version that is there.
place() {
	alone
	[ $A -ef $U ] && cd $A || exit 7
	w=.$1.new
	l=$w/.receipt/files.new
	[ "`md5sum $l 2>/dev/null | cut -c1-32`" = $2 ] || exit 5
	agrees $w $l || exit 5
	paths $l | ( cd $w && xargs -r chmod 644 )
	sed '$d' $l | awk '$3 == 755 { print $4 }' | ( cd $w && xargs -r chmod 755 )
	sync
	# (the radio's grep knows no -x)
	grep -qi "^$1\$" .stock 2>/dev/null && exit 6
	if [ -d $1 ] && ! whole $1 && [ -f $1/$1Meta.lua ]; then exit 6; fi
	# an app whose folder is written with other capitals
	for x in `ls | grep -v "^$1\$" | grep -i "^$1\$"`; do
		[ ! -f $x/${x}Meta.lua ] || exit 6
	done
	mv $l $w/.receipt/files || exit 4
	sync
	if [ -d $1 ]; then [ ! -d .$1.old ] && mv $1 .$1.old || exit 4; fi
	if ! mv $w $1; then
		[ ! -d .$1.old ] || mv .$1.old $1
		exit 4
	fi
	sync
	if [ -d .$1.old ]; then
		listed .$1.old && empty .$1.old $1
		sync
	fi
	# until the radio restarts (its /tmp is memory) the interface has not loaded this version
	echo $1 >> $WAITS
	exit 0
}

# there <Name> <md5 of the list>: whether this very version is in place, whole, also when it is not in use in this start.
there() {
	volume ro || exit 7
	c=5
	cd $A/$1 2>/dev/null && [ "`md5sum .receipt/files 2>/dev/null | cut -c1-32`" = $2 ] && agrees . .receipt/files && c=0
	off
	exit $c
}

# gone <Name> ...: the first step of a Remove, one rename for each app. From then on it is not loaded. It waits for nothing
# but the volume, so that it also reaches a radio that an app restarts again and again. 7 also when a rename did not work.
gone() {
	alone
	started 30 mounted
	volume rw || exit 7
	bad=
	for n in "$@"; do
		for d in $A $L $U; do
			# a reading can have taken the volume off again
			cd $d 2>/dev/null || { [ $d != $A ] || bad=1; continue; }
			if whole $n; then
				[ ! -d .$n.gone ] || settle $n
				[ ! -d .$n.gone ] && mv $n .$n.gone || bad=1
			elif [ -d .$n.old ] && [ ! -d $n ] && [ ! -d .$n.gone ]; then
				# an update was cut off between its two renames: what it was replacing goes, and the new one with it
				mv .$n.old .$n.gone || bad=1
			fi
		done
	done
	off
	[ -z "$bad" ] || exit 7
	since
	exit 0
}

# since: how long ago the radio started, which start it is, and whether the apps are in use in it.
since() {
	echo "up=`up`"
	echo "boot=`cat $R/proc/sys/kernel/random/boot_id`"
	[ $A -ef $U ] && echo tree=yes || echo tree=no
}

about() { grep -E '^[ 	]*(name|version|author)[ 	]*=' $1/.receipt/package.ini 2>/dev/null | sed 's/^[ 	]*/third.of./'; }

# state: what the radio has, read only, as "third." lines. "Installed" needs a whole receipt and every file with its size.
state() {
	# a connection that ends does not end it before off
	trap '' 1 13
	started 15
	on=no
	[ -e $H/on ] && on=yes
	busy=
	working && busy=1
	installer || [ -n "$busy" ] || volume ro
	same=no
	[ $A -ef $U ] && same=yes
	echo "third.on=$on"
	echo "third.apps=`sed -n 1p $H/VERSION 2>/dev/null`"
	echo "third.tree=$same"
	echo "third.firmware=`sed -n 1p $R/etc/squeezeos.version 2>/dev/null`"
	echo "third.apps_names=`sed -n 's#^file /mnt/sbdata/applets/\([^/]*\)/.*#\1#p' $H/VERSION 2>/dev/null | sort -u | tr '\n' ' '`"
	names=
	if mounted; then
		echo "third.made=`sed -n 1p $A/.firmware 2>/dev/null`"
		echo "third.free=`df -k $V | tail -n 1 | awk '{ print $4 }'`"
		names=`cat $A/.stock 2>/dev/null`
	fi
	for d in $A $U; do
		[ $d = $U ] && [ $same = yes ] && continue
		[ $d = $A ] && ! mounted && continue
		cd $d 2>/dev/null || continue
		for n in *; do
			if whole $n; then
				{ sed '$d' $n/.receipt/files; echo =; paths $n/.receipt/files | ( cd $n && xargs -r ls -ln 2>/dev/null ); } | awk -v n=$n '
					$0 == "=" { there = 1; next }
					!there { size[$4] = $2; files++; bytes += $2; next }
					($NF in size) && size[$NF] == $5 { good++ }
					END { print "third.app=" n, (files && good == files ? "yes" : "no"), int((bytes + 1023) / 1024) + files }'
				about $n
			elif [ -f $n/${n}Meta.lua ]; then
				names="$names $n"
			fi
		done
		for x in .*.new .*.old .*.gone; do
			# (while another command works, they are no leftovers)
			[ -d "$x" ] && [ -z "$busy" ] || continue
			echo "third.left=$x"
			about $x
		done
	done
	echo "third.names="$names
	echo "third.waits="`cat $WAITS 2>/dev/null`
	off
	exit 0
}

shift
"$@"
