#!/usr/bin/env bash
# Live tests of geg-gastro against the real ordering portal.
#
#   scripts/live.sh read    reads every page
#   scripts/live.sh order   orders a meal and cancels it again
#
# The login comes from GEG_GASTRO_USERNAME and GEG_GASTRO_PASSWORD or from
# the keychain. GEG_GASTRO_BIN is the binary to test; without it, the
# script builds one. The script prints only "ok" or "failed" for each step:
# the logs of CI are public, so no data of the account may show up. Every
# output goes to a temporary directory, which is removed at the end.
set -euo pipefail

mode=${1:-read}
case "$mode" in
read | order) ;;
*)
	echo "usage: $0 read|order" >&2
	exit 2
	;;
esac

bin=${GEG_GASTRO_BIN:-}
if [ -z "$bin" ]; then
	cargo build --quiet --release -p geg-gastro
	bin=target/release/geg-gastro
fi

work=$(mktemp -d)
failed=0
# The order to cancel at the end, as "<day> <child>", once there is one.
pending=""

cleanup() {
	if [ -n "$pending" ]; then
		# shellcheck disable=SC2086 # two words on purpose
		set -- $pending
		if "$bin" -o json cancel "$1" --child "$2" --yes >/dev/null 2>"$work/error.json"; then
			echo "ok      cancel the test meal after a failure"
		elif jq -e '.status == "not_ordered"' "$work/error.json" >/dev/null 2>&1; then
			echo "ok      no test meal left to cancel"
		else
			echo "failed  cancel the test meal after a failure: cancel it by hand"
			failed=1
		fi
	fi
	rm -rf "$work"
	exit "$failed"
}
trap cleanup EXIT

# Why the call that wrote FILE failed: the status of its error, a fixed code
# like "deadline_passed", never its message, which may hold data of the
# account. Without a status, the answer did not pass the check.
reason() {
	local status
	status=$(jq -r '.status // empty' "$1.err" 2>/dev/null) || status=""
	if [[ "$status" =~ ^[a-z_]{1,40}$ ]]; then
		echo "$status"
	else
		echo "unexpected answer"
	fi
}

# step NAME FILE CHECK ARGS...: runs geg-gastro with ARGS, keeps its JSON in
# FILE below the work directory and checks it with the jq expression CHECK.
# The error of a failed call stays in FILE.err.
step() {
	local name=$1 file=$work/$2 check=$3
	shift 3
	if "$bin" -o json "$@" >"$file" 2>"$file.err" && jq -e "$check" "$file" >/dev/null 2>&1; then
		echo "ok      $name"
	else
		echo "failed  $name ($(reason "$file"))"
		failed=1
		return 1
	fi
}

read_all() {
	step "login" login.json '.username | length > 0' login --check
	step "account" account.json '(.balance.cents | type == "number") and (.children | length > 0)' account
	if step "menu" menu.json '(.id | test("^[0-9]{4}-W[0-9]{2}$")) and (.weeks | length > 0)' menu; then
		local week
		for week in $(jq -r '.weeks[].id' "$work/menu.json"); do
			step "menu of a week" week.json '.id | test("^[0-9]{4}-W[0-9]{2}$")' menu --week "$week" || true
		done
	fi
	step "orders" orders.json '.children | type == "array"' orders
	step "ledger" ledger.json '(.balance.cents | type == "number") and (.entries | type == "array")' ledger
	step "invoices" invoices.json '.invoices | type == "array"' invoices list
	step "standing orders" subscription.json '.children | type == "array"' subscription
}

# Sets target to the latest open day on which a child has no meal yet, and a
# meal that can be ordered and ordered again after a cancellation, as
# "<day> <child number> <line>", or to nothing if no week has one. Fails if a
# week cannot be read.
free_day() {
	local week
	target=""
	for week in $(jq -r '.weeks[].id' "$work/menu.json" | sort -r); do
		step "menu of a week" candidate.json '.children | type == "array"' menu --week "$week" || return
		target=$(jq -r '
			[.children[] | select(.child_id != null) | .child_id as $child
			 | .days[] | select(.closed == null)
			 | select(all(.meals[]; .ordered == 0))
			 | .date as $day
			 | .meals[] | select(.orderable and .can_order and .can_reorder)
			 | "\($day) \($child) \(.line)"]
			| sort | last // empty' "$work/candidate.json") || {
			echo "failed  find a free day"
			failed=1
			return 1
		}
		if [ -n "$target" ]; then
			return
		fi
	done
}

# Whether the order in FILE.err was refused before anything was ordered: a
# check of the client or a refusal of the portal. After a timeout or an
# unexpected answer, the meal may be ordered all the same.
refused() {
	jq -e '.status | IN("credentials_missing", "keychain_error", "login_failed",
		"ambiguous_child", "unknown_child", "unknown_menu", "no_menu",
		"day_already_ordered", "deadline_passed", "portal_error",
		"invalid_input", "config_error")' "$work/$1.err" >/dev/null 2>&1
}

order_and_cancel() {
	# The steps run with errexit off (the caller is in an || list), so each
	# one that the next ones need returns on failure.
	step "account" account.json '.balance.cents | type == "number"' account || return
	step "menu" menu.json '.weeks | length > 0' menu || return
	# No meal costs more than this; with less, the portal would refuse.
	if jq -e '.balance.cents < 1000' "$work/account.json" >/dev/null; then
		echo "skipped order: the balance is too low"
		return
	fi
	local target day child line before
	free_day || return
	if [ -z "$target" ]; then
		echo "skipped order: no free day to order on"
		return
	fi
	read -r day child line <<<"$target"
	before=$(jq '.balance.cents' "$work/account.json")
	# Unless the order is refused, the meal may be ordered whatever the answer:
	# cancel it at the end unless the cancellation below succeeds. A refused
	# order leaves the day alone, as someone may have ordered on it meanwhile.
	pending="$day $child"
	if ! step "order" order.json '.ordered == 1 and .change.cents < 0' order "$day" "$line" --child "$child" --yes; then
		if refused order.json; then
			pending=""
		fi
		return 1
	fi
	step "balance after the order" balance.json \
		".balance.cents == $before + $(jq '.change.cents' "$work/order.json")" account
	step "cancel" cancel.json '.ordered == 0 and .change.cents > 0' cancel "$day" --child "$child" --yes || return
	pending=""
	step "balance after the cancellation" balance.json ".balance.cents == $before" account
}

case "$mode" in
read) read_all || true ;;
order) order_and_cancel || true ;;
esac
