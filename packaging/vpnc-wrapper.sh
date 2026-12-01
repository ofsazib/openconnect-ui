#!/bin/sh
# vpnc-wrapper (task 025): openconnect's `--script=` for every Tunnel. The bundle step copies this
# file to the bundled tree's etc/vpnc-wrapper and `helper --install-openconnect` installs it as
# /Library/PrivilegedHelperTools/<bundle id>/openconnect/etc/vpnc-wrapper (root:wheel 0755, task
# 031); the Helper's copy check hashes it like every file of the copy. openconnect runs it
# as root (`/bin/sh -c <path>`) for every reason (pre-init, connect, disconnect, reconnect,
# attempt-reconnect), with the environment the Helper set (PATH, STDBUF1, LC_ALL and the Profile's
# OCUI_* variables) plus openconnect's own variables.
#
# What it reads (closed list): OCUI_ROUTING_MODE (`server` or `only`), OCUI_INCLUDE_<n> and
# OCUI_EXTRA_<n> for n = 0..64, OCUI_DNS_MODE (`server` or `custom`, task 026), OCUI_DNS_<n> for
# n = 0..4 and OCUI_SEARCH_<n> for n = 0..8 (all by /usr/bin/printenv: exit 0 present, 1 absent,
# any other status refused), openconnect's CISCO_SPLIT_INC, CISCO_IPV6_SPLIT_INC,
# INTERNAL_IP6_ADDRESS and INTERNAL_IP6_NETMASK, and its own $0. No other variable is read or
# changed, except the CISCO_SPLIT_INC* / CISCO_IPV6_SPLIT_INC* entries below, INTERNAL_IP4_DNS,
# INTERNAL_IP6_DNS and CISCO_DEF_DOMAIN (`custom` only, below), and the OCUI_* names listed above
# (unset before vpnc-script runs; any other OCUI_* name passes through unread). PATH and IFS are
# set here first.
#
# Each OCUI_INCLUDE_<n> / OCUI_EXTRA_<n> value must be (closed list of what passes):
#   IPv4  a.b.c.d/len   octets 0-255 without a leading zero, len 8-32
#   IPv6  8 groups of 4 lowercase hex digits joined by ":", then /len, len 16-128
# with every host bit zero, not overlapping 0.0.0.0/8, 127.0.0.0/8, 169.254.0.0/16, 224.0.0.0/4,
# ::/16, fe80::/10 or ff00::/8, and not repeating an earlier value of either list. Present indices
# run from 0 with no gap; index 64 present (more than 64) is refused; a present empty value is
# refused; `only` needs at least one OCUI_INCLUDE_<n> and `server` allows none.
#
# Each OCUI_DNS_<n> value (a DNS server, task 026) must be (closed list of what passes):
#   IPv4  a.b.c.d   octets 0-255 without a leading zero
#   IPv6  8 groups of 4 lowercase hex digits joined by ":"
# not inside 0.0.0.0/8, 127.0.0.0/8, 169.254.0.0/16, 224.0.0.0/4, 240.0.0.0/4, ::/16, fe80::/10
# or ff00::/8, and not repeating an earlier server. Each OCUI_SEARCH_<n> value (a search domain)
# must be 1-253 bytes of a-z 0-9 - and ".", in labels of 1-63 bytes that do not start or end with
# "-" (no empty label: no leading, trailing or doubled "."), whose last label is not all digits,
# and not repeating an earlier domain. Present indices run from 0 with no gap; OCUI_DNS_4 or
# OCUI_SEARCH_8 present (over the caps of 4 and 8) is refused; a present empty value is refused;
# `custom` needs at least one OCUI_DNS_<n>, and `server` allows no OCUI_DNS_<n> and no
# OCUI_SEARCH_<n>.
#
# Then:
#   only    the server's CISCO_SPLIT_INC entries are unset and replaced by the IPv4 entries
#           (include, then extra; CISCO_SPLIT_INC=0 when none). When the gateway assigned IPv6
#           (INTERNAL_IP6_ADDRESS or INTERNAL_IP6_NETMASK non-empty) the server's
#           CISCO_IPV6_SPLIT_INC entries are replaced by the IPv6 entries (count 0 when none);
#           otherwise every CISCO_IPV6_SPLIT_INC* variable is unset.
#   server  when the server sent CISCO_SPLIT_INC (a split tunnel) the IPv4 extras are appended
#           to its list; when it did not (a full tunnel) nothing is added. The same for IPv6 with
#           CISCO_IPV6_SPLIT_INC, and only when the gateway assigned IPv6.
#   CISCO_SPLIT_EXC* is never touched.
# DNS (task 026):
#   custom  INTERNAL_IP4_DNS = every server in Profile order, joined by one space (IPv6 servers
#           too: vpnc-script's macOS branch reads only this variable, and its sinks take IPv6);
#           INTERNAL_IP6_DNS = the IPv6 servers joined by one space, or unset when there is none;
#           CISCO_DEF_DOMAIN = the search domains joined by one space, or unset when there is
#           none.
#   server  INTERNAL_IP4_DNS, INTERNAL_IP6_DNS and CISCO_DEF_DOMAIN are left as openconnect set
#           them. CISCO_SPLIT_DNS is never touched.
# Routing and DNS run the same for every reason, so the disconnect phase restores from the same
# values the connect phase applied.
# Finally it runs ${0%vpnc-wrapper}vpnc-script (the pinned vpnc-script beside it) with the same
# arguments. $0 must be absolute, hold only A-Z a-z 0-9 / . _ - and end in `vpnc-wrapper`.
#
# Anything refused: one stderr line `vpnc-wrapper: refused <NAME>` (a variable name or $0, never a
# value) and exit 3; vpnc-script does not run.
set -eu
set -f
PATH=/usr/bin:/bin:/usr/sbin:/sbin
export PATH
# IFS: space, tab, newline (built with the printf builtin so no editor can strip it).
IFS=$(printf ' \t\nx')
IFS=${IFS%x}
ifs=$IFS
nl=$(printf '\nx')
nl=${nl%x}

refuse() {
	echo "vpnc-wrapper: refused $1" >&2
	exit 3
}

case $0 in
/*) ;;
*) refuse '$0' ;;
esac
case $0 in
*[!A-Za-z0-9/._-]*) refuse '$0' ;;
esac
case $0 in
*vpnc-wrapper) ;;
*) refuse '$0' ;;
esac
script=${0%vpnc-wrapper}vpnc-script

# present NAME: status 0 when NAME is set, 1 when it is not; any other printenv status refuses.
present() {
	if /usr/bin/printenv "$1" >/dev/null; then
		return 0
	else
		st=$?
		if [ "$st" -eq 1 ]; then
			return 1
		fi
		refuse "$1"
	fi
}

# value NAME: sets v to NAME's value (a set name only); an empty value refuses. The `x` keeps a
# trailing newline of the value, which then fails the checks.
value() {
	v=$(/usr/bin/printenv "$1" && echo x) || refuse "$1"
	v=${v%x}
	v=${v%"$nl"}
	[ -n "$v" ] || refuse "$1"
}

# check_v4: a (address) and len are set; sets family, addr, mask (dotted).
check_v4() {
	case $a in
	*[!0-9.]*) return 1 ;;
	*.*.*.*.*) return 1 ;;
	?*.?*.?*.?*) ;;
	*) return 1 ;;
	esac
	if [ "$len" -lt 8 ] || [ "$len" -gt 32 ]; then
		return 1
	fi
	IFS=.
	set -- $a
	IFS=$ifs
	[ $# -eq 4 ] || return 1
	ip=0
	for o in "$@"; do
		case $o in
		'' | *[!0-9]* | 0?* | ????*) return 1 ;;
		esac
		[ "$o" -le 255 ] || return 1
		ip=$((ip * 256 + o))
	done
	m=$(((0xffffffff << (32 - len)) & 0xffffffff))
	[ $((ip & ~m & 0xffffffff)) -eq 0 ] || return 1
	for r in "0 8" "2130706432 8" "2851995648 16" "3758096384 4"; do
		set -- $r
		ml=$len
		if [ "$2" -lt "$ml" ]; then
			ml=$2
		fi
		mm=$(((0xffffffff << (32 - ml)) & 0xffffffff))
		[ $((ip & mm)) -ne $(($1 & mm)) ] || return 1
	done
	family=4
	addr=$a
	mask=$(((m >> 24) & 255)).$(((m >> 16) & 255)).$(((m >> 8) & 255)).$((m & 255))
}

# check_v6: a (address) and len are set; sets family, addr.
check_v6() {
	case $a in
	*[!0-9a-f:]*) return 1 ;;
	????:????:????:????:????:????:????:????) ;;
	*) return 1 ;;
	esac
	if [ "$len" -lt 16 ] || [ "$len" -gt 128 ]; then
		return 1
	fi
	IFS=:
	set -- $a
	IFS=$ifs
	[ $# -eq 8 ] || return 1
	i=0
	for g in "$@"; do
		case $g in
		[0-9a-f][0-9a-f][0-9a-f][0-9a-f]) ;;
		*) return 1 ;;
		esac
		gv=$((0x$g))
		lo=$((i * 16))
		if [ "$len" -ge $((lo + 16)) ]; then
			:
		elif [ "$len" -le "$lo" ]; then
			[ "$gv" -eq 0 ] || return 1
		else
			[ $((gv & ((1 << (16 - (len - lo))) - 1))) -eq 0 ] || return 1
		fi
		i=$((i + 1))
	done
	g1=$((0x$1))
	[ "$g1" -ne 0 ] || return 1
	[ $((g1 & 65472)) -ne 65152 ] || return 1
	[ $((g1 & 65280)) -ne 65280 ] || return 1
	family=6
	addr=$a
}

# check_net VALUE: the rule in the header; sets family, addr, len (and mask for IPv4).
check_net() {
	case $1 in
	*/*/*) return 1 ;;
	?*/?*) ;;
	*) return 1 ;;
	esac
	a=${1%/*}
	len=${1#*/}
	case $len in
	'' | *[!0-9]* | 0* | ????*) return 1 ;;
	esac
	case $a in
	*:*) check_v6 ;;
	*) check_v4 ;;
	esac
}

# read_list PREFIX: reads PREFIX0..PREFIX64; appends to v4 / v6; sets count.
read_list() {
	n=0
	count=0
	gap=0
	while [ "$n" -le 64 ]; do
		name=$1$n
		if present "$name"; then
			[ "$gap" -eq 0 ] || refuse "$name"
			[ "$n" -lt 64 ] || refuse "$name"
			value "$name"
			check_net "$v" || refuse "$name"
			case " $seen " in
			*" $v "*) refuse "$name" ;;
			esac
			seen="$seen $v"
			if [ "$family" = 4 ]; then
				v4="$v4 $addr/$mask/$len"
			else
				v6="$v6 $addr/$len"
			fi
			count=$((count + 1))
		else
			gap=1
		fi
		n=$((n + 1))
	done
}

# check_server VALUE: an OCUI_DNS_<n> value (the rule in the header); sets family.
check_server() {
	case $1 in
	*:*) check_net "$1/128" ;;
	*)
		check_net "$1/32" || return 1
		[ "${1%%.*}" -lt 240 ] || return 1
		;;
	esac
}

# check_domain VALUE: an OCUI_SEARCH_<n> value (the rule in the header). The letters are listed
# one by one so no locale's collation can widen a range.
check_domain() {
	case $1 in
	'' | *[!abcdefghijklmnopqrstuvwxyz0123456789.-]* | .* | *. | *..* | -* | *- | *.-* | *-.*)
		return 1
		;;
	esac
	[ "${#1}" -le 253 ] || return 1
	IFS=.
	set -- $1
	IFS=$ifs
	last=''
	for l in "$@"; do
		[ "${#l}" -le 63 ] || return 1
		last=$l
	done
	case $last in
	*[!0123456789]*) ;;
	*) return 1 ;;
	esac
}

# read_dns: reads OCUI_DNS_0..4; appends every server to dns_all and the IPv6 ones to dns6; sets
# nservers.
read_dns() {
	n=0
	nservers=0
	gap=0
	dseen=''
	while [ "$n" -le 4 ]; do
		name=OCUI_DNS_$n
		if present "$name"; then
			[ "$gap" -eq 0 ] || refuse "$name"
			[ "$n" -lt 4 ] || refuse "$name"
			value "$name"
			check_server "$v" || refuse "$name"
			case " $dseen " in
			*" $v "*) refuse "$name" ;;
			esac
			dseen="$dseen $v"
			dns_all="$dns_all $v"
			if [ "$family" = 6 ]; then
				dns6="$dns6 $v"
			fi
			nservers=$((nservers + 1))
		else
			gap=1
		fi
		n=$((n + 1))
	done
}

# read_search: reads OCUI_SEARCH_0..8; appends each domain to domains; sets nsearch.
read_search() {
	n=0
	nsearch=0
	gap=0
	while [ "$n" -le 8 ]; do
		name=OCUI_SEARCH_$n
		if present "$name"; then
			[ "$gap" -eq 0 ] || refuse "$name"
			[ "$n" -lt 8 ] || refuse "$name"
			value "$name"
			check_domain "$v" || refuse "$name"
			case " $domains " in
			*" $v "*) refuse "$name" ;;
			esac
			domains="$domains $v"
			nsearch=$((nsearch + 1))
		else
			gap=1
		fi
		n=$((n + 1))
	done
}

# server_count NAME VALUE: a server count must be 0 or a number without a leading zero (≤ 4
# digits).
server_count() {
	case $2 in
	0) ;;
	'' | *[!0-9]* | 0* | ?????*) refuse "$1" ;;
	esac
}

# clear4 N / clear6 N: unset the server's first N IPv4 / IPv6 entries.
clear4() {
	i=0
	while [ "$i" -lt "$1" ]; do
		for f in ADDR MASK MASKLEN PROTOCOL SPORT DPORT; do
			unset "CISCO_SPLIT_INC_${i}_$f"
		done
		i=$((i + 1))
	done
}
clear6() {
	i=0
	while [ "$i" -lt "$1" ]; do
		for f in ADDR MASKLEN; do
			unset "CISCO_IPV6_SPLIT_INC_${i}_$f"
		done
		i=$((i + 1))
	done
}

# add4 FROM / add6 FROM: export the collected entries from index FROM; sets i to the new count.
add4() {
	i=$1
	for e in $v4; do
		rest=${e#*/}
		export "CISCO_SPLIT_INC_${i}_ADDR=${e%%/*}"
		export "CISCO_SPLIT_INC_${i}_MASK=${rest%/*}"
		export "CISCO_SPLIT_INC_${i}_MASKLEN=${rest#*/}"
		i=$((i + 1))
	done
}
add6() {
	i=$1
	for e in $v6; do
		export "CISCO_IPV6_SPLIT_INC_${i}_ADDR=${e%/*}"
		export "CISCO_IPV6_SPLIT_INC_${i}_MASKLEN=${e#*/}"
		i=$((i + 1))
	done
}

if present OCUI_ROUTING_MODE; then
	value OCUI_ROUTING_MODE
	mode=$v
else
	refuse OCUI_ROUTING_MODE
fi
case $mode in
server | only) ;;
*) refuse OCUI_ROUTING_MODE ;;
esac

v4=''
v6=''
seen=''
read_list OCUI_INCLUDE_
included=$count
read_list OCUI_EXTRA_
case $mode in
only) [ "$included" -gt 0 ] || refuse OCUI_INCLUDE_0 ;;
server) [ "$included" -eq 0 ] || refuse OCUI_INCLUDE_0 ;;
esac

if present OCUI_DNS_MODE; then
	value OCUI_DNS_MODE
	dns_mode=$v
else
	refuse OCUI_DNS_MODE
fi
case $dns_mode in
server | custom) ;;
*) refuse OCUI_DNS_MODE ;;
esac
dns_all=''
dns6=''
domains=''
read_dns
read_search
case $dns_mode in
custom) [ "$nservers" -gt 0 ] || refuse OCUI_DNS_0 ;;
server)
	[ "$nservers" -eq 0 ] || refuse OCUI_DNS_0
	[ "$nsearch" -eq 0 ] || refuse OCUI_SEARCH_0
	;;
esac

old4=${CISCO_SPLIT_INC-}
old6=${CISCO_IPV6_SPLIT_INC-}
if [ -n "${CISCO_SPLIT_INC+set}" ]; then
	server_count CISCO_SPLIT_INC "$old4"
fi
if [ -n "${CISCO_IPV6_SPLIT_INC+set}" ]; then
	server_count CISCO_IPV6_SPLIT_INC "$old6"
fi
gateway6=no
if [ -n "${INTERNAL_IP6_ADDRESS-}" ] || [ -n "${INTERNAL_IP6_NETMASK-}" ]; then
	gateway6=yes
fi

if [ "$mode" = only ]; then
	clear4 "${old4:-0}"
	add4 0
	export "CISCO_SPLIT_INC=$i"
	clear6 "${old6:-0}"
	if [ "$gateway6" = yes ]; then
		add6 0
		export "CISCO_IPV6_SPLIT_INC=$i"
	else
		unset CISCO_IPV6_SPLIT_INC
	fi
else
	if [ -n "${CISCO_SPLIT_INC+set}" ]; then
		add4 "$old4"
		export "CISCO_SPLIT_INC=$i"
	fi
	if [ "$gateway6" = yes ] && [ -n "${CISCO_IPV6_SPLIT_INC+set}" ]; then
		add6 "$old6"
		export "CISCO_IPV6_SPLIT_INC=$i"
	fi
fi

if [ "$dns_mode" = custom ]; then
	export "INTERNAL_IP4_DNS=${dns_all# }"
	if [ -n "$dns6" ]; then
		export "INTERNAL_IP6_DNS=${dns6# }"
	else
		unset INTERNAL_IP6_DNS
	fi
	if [ -n "$domains" ]; then
		export "CISCO_DEF_DOMAIN=${domains# }"
	else
		unset CISCO_DEF_DOMAIN
	fi
fi

unset OCUI_ROUTING_MODE OCUI_DNS_MODE
n=0
while [ "$n" -le 64 ]; do
	unset "OCUI_INCLUDE_$n" "OCUI_EXTRA_$n"
	n=$((n + 1))
done
n=0
while [ "$n" -le 8 ]; do
	unset "OCUI_SEARCH_$n"
	if [ "$n" -le 4 ]; then
		unset "OCUI_DNS_$n"
	fi
	n=$((n + 1))
done

exec "$script" ${1+"$@"}
