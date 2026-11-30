# shellcheck shell=bash
# P8 persuasion scenarios, sourced by native-test.sh. ps0 is a spike: it fails when it could not
# measure something; what it measured (ps0-*.json, the log, the captures) has to be read.
# shellcheck disable=SC2154

PS_OFFER='{buy:{id:"minecraft:emerald",count:20},sell:{id:"minecraft:book",count:1},maxUses:64,uses:0,priceMultiplier:0.05f,specialPrice:0,demand:DEMAND,xp:1,rewardExp:1b}'

# ps_try LABEL COMMAND...: a game control call that must work; its answer goes to ps0-LABEL.json.
ps_try() {
  local label="$1"; shift
  if ctl "$@" > "$dir/ps0-$label.json"; then return 0; fi
  k_fail "$label: ctl $* did not work"; return 1
}
# ps_nbt LABEL TAG: the offers on the entity; an answer about them, or their absence, must have come.
ps_nbt() {
  ps_try "$1" command "data get entity @e[tag=$2,limit=1] Offers" || true
  grep -aEq 'following entity data|Found no elements matching' "$dir/ps0-$1.json" ||
    k_fail "$1: no answer about the offers: $(head -c 200 "$dir/ps0-$1.json")"
}

# ps_lines REGEX: how many lines of the running launch match.
ps_lines() { grep -aEc -- "$1" "$sockdir/l$launch_no.log" || true; }

# ps_id KIND LABEL: the id of the only such entity in reach, in $id.
ps_id() {
  ps_try "entities-$2" entities 8 "$1" || true
  # Exactly one: the id clicked and the tagged entity read are then the same.
  id="$(jq -r '[.entities[]? | select(.id | type == "number") | .id] | if length == 1 then .[0] else empty end' "$dir/ps0-entities-$2.json")"
  if [[ -n "$id" ]]; then k_ok "$2 id=$id"; else k_fail "$2: not exactly one $1 in reach"; fi
}

# ps_open LABEL / ps_close: the trade window must really open and close (the mod's own hooks say so).
ps_open() {
  local before; before="$(ps_lines 'event=spike_menu state=open menu=minecraft:merchant')"
  ctl command "give @s minecraft:emerald 64" >/dev/null  # no purchase runs short
  ps_try "$1-open" interact-entity "$id" || true
  ctl wait 5 >/dev/null
  ps_try "$1-menu" menu || true
  if (( $(ps_lines 'event=spike_menu state=open menu=minecraft:merchant') > before )); then k_ok "$1 opened"
  else k_fail "$1: the trade did not open"; fi
}
ps_close() {
  local before; before="$(ps_lines 'event=spike_menu state=closed')"
  ctl close >/dev/null || true
  ctl wait 10 >/dev/null
  if (( $(ps_lines 'event=spike_menu state=closed') > before )); then k_ok "$1 closed"
  else k_fail "$1: the trade did not close"; fi
}

# ps_write LABEL PERCENT: written in this merchant's offers, whether its trade is open or not.
ps_write() {
  wrote="$(ps_lines "event=spike_write entity=$id .*ok=true")"
  ps_try "$1-order" command "mistbrn-test persuade $2" || true
  ctl wait 5 >/dev/null
  if (( $(ps_lines "event=spike_write entity=$id .*ok=true") > wrote )); then k_ok "$1 written"
  else k_fail "$1: nothing written"; fi
}

# ps_mem LABEL [SPECIAL]: a fresh reading of the first offer in the game's memory (not its NBT);
# with SPECIAL, its special price must be that one.
ps_mem() {
  local before now line
  before="$(ps_lines "event=spike_read entity=$id ")"
  ps_try "$1-read-order" command "mistbrn-test persuade 1000" || true
  ctl wait 5 >/dev/null
  now="$(ps_lines "event=spike_read entity=$id ")"
  line="$({ grep -aE "event=spike_read entity=$id " "$sockdir/l$launch_no.log" || true; } | tail -1)"
  echo "MEMORY $1 $line" | tee -a "$dir/report.txt"
  (( now > before )) || { k_fail "$1: no fresh reading of the offers"; return 0; }
  [[ "$line" =~ special=(-?[0-9]+) ]] || { k_fail "$1: no offer in '$line'"; return 0; }
  if [[ -n "${2:-}" && "${BASH_REMATCH[1]}" != "$2" ]]; then k_fail "$1: special ${BASH_REMATCH[1]}, expected $2"; fi
}

# ps_count ITEM: how many the player has; an unreadable inventory ends the run.
ps_count() { ctl inventory | jq -er --arg i "minecraft:$1" '.counts | if type == "object" then .[$i] // 0 else error("no counts") end'; }

# ps_pay LABEL: with the trade open, clicks its first offer (which moves the emeralds in, as
# Horizon's own lan_e2e.py does it: the result is slot 650); the result must be there.
# ps_take LABEL TAG: takes one result, reads the offers, closes and reads them again. What it
# charged, or that it sold nothing, is written down, not judged.
ps_merchant_open() {
  ps_try "$1-screen" screen || true
  if jq -e '.station == "Merchant"' "$dir/ps0-$1-screen.json" >/dev/null; then k_ok "$1: trade on screen"
  else k_fail "$1: no trade on screen"; fi
}
ps_slots() { jq -c '[.slots[]? | select(.slot >= 600 and .stack != null) | [.slot, .stack.item, .stack.count]]' "$dir/ps0-$1.json"; }
ps_pay() {
  emeralds="$(ps_count emerald)"; books="$(ps_count book)"
  ctl click-gui -1 28 >/dev/null || k_fail "$1: the offer could not be clicked"
  ctl wait 10 >/dev/null
  ps_try "$1-paid" menu || true
  echo "PAID $1 $(ps_slots "$1-paid")" | tee -a "$dir/report.txt"
  if [[ "$(ps_slots "$1-paid")" == *'[650,"minecraft:book",1]'* ]]; then k_ok "$1: paid, result ready"
  else k_fail "$1: no result after paying"; fi
}
ps_take() {
  local traded trade now
  traded="$(ps_lines "event=spike_traded merchant=$id ")"; trade="$(ps_lines "event=spike_trade player=[0-9]+ entity=$id\$")"
  ps_try "$1-before-take" menu || true
  p5_screenshot "ps0-$1-before-take"
  echo "BEFORE_TAKE $1 $(ps_slots "$1-before-take")" | tee -a "$dir/report.txt"
  ctl click-slot 650 >/dev/null || k_fail "$1: the result slot could not be clicked"
  ctl wait 5 >/dev/null
  ps_try "$1-taken" menu || true
  echo "TAKEN $1 $(ps_slots "$1-taken")" | tee -a "$dir/report.txt"
  ps_nbt "$1-taken-nbt" "$2"
  echo "HOOKS $1 trade_with_villager=$(( $(ps_lines "event=spike_traded merchant=$id ") - traded )) player_trade=$(( $(ps_lines "event=spike_trade player=[0-9]+ entity=$id\$") - trade ))" | tee -a "$dir/report.txt"
  ps_close "$1"
  ps_nbt "$1-closed-nbt" "$2"
  now="$(ps_count book)"; books=$(( now - books )); now="$(ps_count emerald)"; emeralds=$(( emeralds - now ))
  echo "BOUGHT $1 charged=$emeralds books=$books" | tee -a "$dir/report.txt"
  # The controls, with nothing written, must sell: without them a silent click proves nothing.
  if [[ "$1" == *-plain ]] && (( books != 1 || emeralds <= 0 )); then k_fail "$1: the control purchase did not happen"; fi
}
ps_buy() { ps_pay "$1"; ps_take "$1" "$2"; }
# ps_live LABEL TAG PERCENT: the offer is selected and paid for, and only then written.
ps_live() { ps_open "$1"; ps_pay "$1"; ps_merchant_open "$1-before"; ps_write "$1" "$3"; ps_merchant_open "$1-after"; ps_take "$1" "$2"; }

# ps_has LABEL FILE REGEX: a fixture condition that must hold before it is measured.
ps_has() {
  if grep -aEq -- "$3" "$dir/ps0-$2.json"; then k_ok "$1"; else k_fail "$1: $(head -c 300 "$dir/ps0-$2.json")"; fi
}
# ps_save LABEL: a save that answered.
ps_save() { ps_try "$1-save" save || true; }

# ps_merchant KIND TAG NBT: summoned in reach; ps_away TAG: out of the spike's 8 blocks.
ps_merchant() {
  echo "== $2" | tee -a "$dir/report.txt"
  ps_try "$2-summon" command "summon minecraft:$1 514.5 100 512.5 {NoAI:1b,PersistenceRequired:1b,Tags:[\"$2\"]$3}" || true
  ctl wait 10 >/dev/null
  ps_id "$1" "$2"
}
ps_here() { ctl command "tp @e[tag=$1] 514.5 100 512.5" >/dev/null; ctl wait 10 >/dev/null; }
ps_away() { ctl command "tp @e[tag=$1] 535.5 100 512.5" >/dev/null; ctl wait 10 >/dev/null; }

# ps_relaunch: the same world with the test commands, the player back in front of the box.
ps_relaunch() {
  launch MISTBRN_TEST_SCENARIO=p4
  ctl wait-for loaded --timeout 120 >/dev/null
  ctl command "gamemode survival" >/dev/null
  ctl command "tp @s 512.5 100 512.5" >/dev/null
  ctl wait 20 >/dev/null
}

ps_scenario() {
  local id="" wrote=0 emeralds=0 books=0 kind tag uuid offers data
  data=',VillagerData:{profession:"minecraft:librarian",level:2,type:"minecraft:plains"}'
  offers=",Offers:{Recipes:[${PS_OFFER/DEMAND/0}]}"
  p4_fixture
  ctl command "gamemode survival" >/dev/null
  ctl command "effect give @s minecraft:resistance 9999 4 true" >/dev/null
  ps_try uuid command "data get entity @s UUID" || true
  uuid="$(grep -aom1 '\[I;[^]]*\]' "$dir/ps0-uuid.json" || true)"
  [[ -n "$uuid" ]] || k_fail "no player UUID"

  for kind in villager wandering_trader; do
    tag="$kind"
    if [[ "$kind" == villager ]]; then ps_merchant "$kind" "$tag" "$data$offers"
    else ps_merchant "$kind" "$tag" "$offers"; fi
    ps_nbt "$tag-before-nbt" "$tag"
    ps_open "$tag-plain"; ps_buy "$tag-plain" "$tag"
    # Written closed, then opened and bought.
    ps_write "$tag-written" 50
    ps_nbt "$tag-written-nbt" "$tag"; ps_mem "$tag-written-shut" -10
    ps_open "$tag-written"; ps_mem "$tag-written-opened"; ps_buy "$tag-written" "$tag"
    # Opened, then written with the window open and bought.
    ps_write "$tag-undone" 0
    ps_live "$tag-live" "$tag" 80
    ps_open "$tag-reopened"; ps_nbt "$tag-reopened-nbt" "$tag"; ps_close "$tag-reopened"
    # What closing alone does: written with the trade open, read, closed without buying, read.
    ps_write "$tag-shut-zero" 0
    ps_open "$tag-shut"; ps_write "$tag-shut" 50; ps_merchant_open "$tag-shut-written"
    ps_nbt "$tag-shut-before-nbt" "$tag"; ps_mem "$tag-shut-before" -10
    ps_close "$tag-shut"; ps_mem "$tag-shut-closed"; ps_nbt "$tag-shut-closed-nbt" "$tag"
    # Put back to nothing, then left with a discount for the first cut.
    ps_write "$tag-zero" 0
    ps_nbt "$tag-zero-nbt" "$tag"
    ps_write "$tag-left" 50
    ps_nbt "$tag-left-nbt" "$tag"
    ps_away "$tag"
  done

  # The player's own reputation (100) and the offer's own demand.
  ps_merchant villager reputed "$data$offers,Gossips:[{Type:\"major_positive\",Value:20,Target:$uuid}]"
  ps_try reputed-gossips command "data get entity @e[tag=reputed,limit=1] Gossips" || true
  ps_has "the villager holds the player's reputation" reputed-gossips "major_positive.*20|20.*major_positive"
  if grep -aFq -- "$uuid" "$dir/ps0-reputed-gossips.json"; then k_ok "that reputation is the player's"; else k_fail "reputation of someone else"; fi
  ps_open reputed-plain; ps_nbt reputed-plain-nbt reputed; ps_buy reputed-plain reputed
  ps_write reputed-written 50
  ps_open reputed-written; ps_mem reputed-written-opened; ps_nbt reputed-written-nbt reputed; ps_buy reputed-written reputed
  ps_live reputed-live reputed 50
  ps_away reputed
  ps_merchant villager demanded "$data,Offers:{Recipes:[${PS_OFFER/DEMAND/10}]}"
  ps_nbt demanded-before-nbt demanded
  ps_has "the offer has demand 10" demanded-before-nbt "demand: ?10"
  ps_open demanded-plain; ps_buy demanded-plain demanded
  ps_write demanded-written 50
  ps_open demanded-written; ps_mem demanded-written-opened; ps_buy demanded-written demanded
  ps_live demanded-live demanded 50
  ps_away demanded

  # Offers not rolled before the first trade: an order with the window shut writes nothing.
  ps_merchant villager unrolled "$data"
  wrote="$(ps_lines 'event=spike_write')"
  ps_try unrolled-order command "mistbrn-test persuade 50" || true
  ctl wait 5 >/dev/null
  (( $(ps_lines "event=spike_asked entity=$id offers=Some\\(0\\)") > 0 )) || k_fail "unrolled: the order did not read an empty offer list"
  echo "unrolled: $(( $(ps_lines 'event=spike_write') - wrote )) offers written before the first trade" | tee -a "$dir/report.txt"
  ps_open unrolled; ps_write unrolled 50
  ps_nbt unrolled-nbt unrolled
  p5_screenshot ps0-unrolled; ps_close unrolled
  ps_away unrolled

  # First cut: both merchants saved with a discount, no trade open.
  for tag in villager wandering_trader; do
    ps_here "$tag"
  done
  ctl command "tp @e[tag=villager] 514.5 100 510.5" >/dev/null; ctl wait 10 >/dev/null
  for tag in villager wandering_trader; do ps_nbt "$tag-cut1-before-nbt" "$tag"; done
  for tag in villager wandering_trader; do ps_id "$tag" "$tag-cut1-before"; ps_mem "$tag-cut1-before" -10; done
  ps_save cut1; kill_game
  ps_relaunch
  for tag in villager wandering_trader; do ps_id "$tag" "$tag-cut1-loaded"; ps_mem "$tag-cut1-loaded"; ps_nbt "$tag-cut1-loaded-nbt" "$tag"; done
  for tag in villager wandering_trader; do ps_away "$tag"; done
  for tag in villager wandering_trader; do
    ps_nbt "$tag-cut1-nbt" "$tag"
    ps_here "$tag"; ps_id "$tag" "$tag-cut1"
    ps_open "$tag-cut1"; ps_buy "$tag-cut1" "$tag"
    ps_away "$tag"
  done
  # Second and third cut: saved and killed with the trade open and a discount written in it.
  for tag in villager wandering_trader; do
    ps_here "$tag"; ps_id "$tag" "$tag-cut2"
    ps_write "$tag-cut2-zero" 0
    ps_open "$tag-cut2"; ps_write "$tag-cut2" 50; ps_merchant_open "$tag-cut2-written"
    ps_nbt "$tag-cut2-before-nbt" "$tag"; ps_mem "$tag-cut2-before" -10
    ps_save "$tag-cut2"; kill_game
    ps_relaunch
    ps_nbt "$tag-cut2-nbt" "$tag"
    ps_id "$tag" "$tag-cut2-back"; ps_mem "$tag-cut2-loaded"
    ps_open "$tag-cut2-back"; ps_buy "$tag-cut2-back" "$tag"
    ps_away "$tag"
  done
  quit_game
}
