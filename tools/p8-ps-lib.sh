# shellcheck shell=bash
# P8 persuasion scenarios (brass's discount), sourced by native-test.sh.
# shellcheck disable=SC2154

# ps_offer DEMAND: 20 emeralds for a book. PS_SELL: 4 books for an emerald (never discounted).
ps_offer() { echo "{buy:{id:\"minecraft:emerald\",count:20},sell:{id:\"minecraft:book\",count:1},maxUses:64,uses:0,priceMultiplier:0.05f,specialPrice:0,demand:$1,xp:0,rewardExp:0b}"; }
PS_SELL='{buy:{id:"minecraft:book",count:4},sell:{id:"minecraft:emerald",count:1},maxUses:64,uses:0,priceMultiplier:0.05f,specialPrice:0,demand:0,xp:0,rewardExp:0b}'
PS_JOB=',VillagerData:{profession:"minecraft:librarian",level:2,type:"minecraft:plains"}'

# ps_try LABEL COMMAND...: a game control call that must work; its answer goes to LABEL.json.
ps_try() {
  local label="$1"; shift
  if ctl "$@" > "$dir/$scenario-$label.json"; then return 0; fi
  k_fail "$label: ctl $* did not work"; return 1
}
ps_lines() { grep -aEc -- "$1" "$sockdir/l$launch_no.log" || true; }
ps_count() { ctl inventory | jq -er --arg i "minecraft:$1" '.counts | if type == "object" then .[$i] // 0 else error("no counts") end'; }

# ps_seen LABEL REGEX: the running launch's log has it.
ps_seen() {
  if (( $(ps_lines "$2") > 0 )); then k_ok "$1"; else k_fail "$1: no line matches '$2'"; fi
}

# ps_special LABEL TAG INDEX VALUE: that offer's special price in the entity's data (0: none).
ps_special() {
  local value
  ps_try "$1" command "data get entity @e[tag=$2,limit=1] Offers.Recipes[$3]" || true
  if ! grep -aq 'following entity data' "$dir/$scenario-$1.json"; then
    k_fail "$1: no answer about the offer: $(head -c 200 "$dir/$scenario-$1.json")"; return 0
  fi
  value="$({ grep -aoE 'specialPrice"?: ?-?[0-9]+' "$dir/$scenario-$1.json" || true; } | head -1 | grep -oE -- '-?[0-9]+$' || true)"
  if [[ "${value:-0}" == "$4" ]]; then k_ok "$1: special price $4"
  else k_fail "$1: special price ${value:-0}, expected $4"; fi
}

# ps_seller KIND TAG NBT: summoned in reach, the only one there; its id in $id.
ps_seller() {
  echo "== $2" | tee -a "$dir/report.txt"
  ps_try "$2-summon" command "summon minecraft:$1 514.5 100 512.5 {PersistenceRequired:1b,Invulnerable:1b,Tags:[\"$2\"]$3}" || true
  ctl command "effect give @e[tag=$2] minecraft:slowness 9999 255 true" >/dev/null
  ctl wait 10 >/dev/null
  ps_id "$1" "$2"
}
ps_id() {
  ps_try "entities-$2" entities 8 "$1" || true
  id="$(jq -r '[.entities[]? | select(.id | type == "number") | .id] | if length == 1 then .[0] else empty end' "$dir/$scenario-entities-$2.json")"
  if [[ -n "$id" ]]; then k_ok "$2 id=$id"; else k_fail "$2: not exactly one $1 in reach"; fi
}
ps_away() { ctl command "tp @e[tag=$1] 535.5 100 512.5" >/dev/null; ctl wait 10 >/dev/null; }

# ps_station: whether a trade is on the screen.
ps_station() { ctl screen | jq -e '.station == "Merchant"' >/dev/null; }
ps_open() {
  ctl command "give @s minecraft:emerald 64" >/dev/null
  ps_try "$1-open" interact-entity "$id" || true
  ctl wait 10 >/dev/null
  if ps_station; then k_ok "$1: trade open"; else k_fail "$1: no trade on the screen"; fi
}
ps_close() {
  ctl close >/dev/null || true
  ctl wait 10 >/dev/null
  if ps_station; then k_fail "$1: the trade is still open"; fi
}

# ps_buy LABEL PRICE: with the trade open, selects its first offer and takes one book; it must
# have cost PRICE emeralds. The trade stays open.
ps_buy() {
  local emeralds books
  emeralds="$(ps_count emerald)"; books="$(ps_count book)"
  ctl click-gui -1 28 >/dev/null || k_fail "$1: the offer could not be clicked"
  ctl wait 10 >/dev/null
  p5_screenshot "$scenario-$1"
  ctl click-slot 650 >/dev/null || k_fail "$1: the result could not be taken"
  ctl wait 5 >/dev/null
  ctl click-slot 35 >/dev/null || k_fail "$1: the book could not be put away"
  ctl wait 5 >/dev/null
  # What the payment slot still holds goes back to the inventory.
  ctl click-slot 600 shift >/dev/null || true
  ctl wait 5 >/dev/null
  books=$(( $(ps_count book) - books )); emeralds=$(( emeralds - $(ps_count emerald) ))
  if (( books == 1 && emeralds == $2 )); then k_ok "$1: a book for $emeralds emeralds"
  else k_fail "$1: $books books for $emeralds emeralds, expected 1 for $2"; fi
}

# ps_light LABEL: the real key lights brass looking at the seller, and it is persuaded.
ps_light() {
  ctl command "mistbrn-test credit brass 30000" >/dev/null || true
  ctl look-at 514.5 101.2 512.5 >/dev/null
  k_key x 10
  ps_seen "$1: persuaded" "event=persuade entity=$id "
}
ps_dark() { k_key x 10; }

# ps_portal: a real portal to the End under the player. ps_back TAG LABEL KIND: back from it.
# The seller may keep the written price (the game refuses every write after a crossing: only
# noted), but its next trade charges the full price and leaves nothing written.
ps_portal() {
  ctl command "forceload add 512 512" >/dev/null
  ctl command "setblock 512 100 512 minecraft:end_portal" >/dev/null
  ctl wait 60 >/dev/null
  ctl wait-for loaded --timeout 120 >/dev/null; ctl wait 40 >/dev/null
  ctl state > "$dir/$scenario-end.json"
  if grep -aq 'minecraft:the_end' "$dir/$scenario-end.json"; then k_ok "in the End"; else k_fail "did not reach the End"; fi
}
ps_back() {
  ctl command "execute in minecraft:overworld run setblock 512 100 512 minecraft:air" >/dev/null
  ps_try "$2-left" command "data get entity @e[tag=$1,limit=1] Offers.Recipes[0]" || true
  echo "LEFT $2 $(grep -aoE 'specialPrice"?: ?-?[0-9]+' "$dir/$scenario-$2-left.json" || echo none)" | tee -a "$dir/report.txt"
  ctl command "execute in minecraft:overworld run tp @s 512.5 100 512.5" >/dev/null
  ctl wait 40 >/dev/null; ctl wait-for loaded --timeout 120 >/dev/null; ctl wait 40 >/dev/null
  ps_id "$3" "$2-back"
  ps_open "$2-back"; ps_special "$2-back" "$1" 0 0
  ps_buy "$2-back" 20; ps_close "$2-back"
  ps_special "$2-back-closed" "$1" 0 0
}

ps_setup() {
  p8_zb
  ctl command "difficulty peaceful" >/dev/null
  ctl command "time set noon" >/dev/null
}

# ps_relaunch: the same world with the test commands, the player back in front of the seller.
ps_relaunch() {
  launch MISTBRN_TEST_SCENARIO=p4
  ctl wait-for loaded --timeout 120 >/dev/null
  ctl command "gamemode survival" >/dev/null
  ctl command "tp @s 512.5 100 512.5" >/dev/null
  ctl wait 20 >/dev/null
}

ps_scenario() {
  local id="" uuid kind tag data code before after
  case "$scenario" in
    ps1)  # the innate discount on a villager: only with the trade open, with the reputation and
          # the demand kept, never on what is not paid with emeralds; every way it ends
      ps_setup
      ps_seller villager v "$PS_JOB,NoAI:1b,Offers:{Recipes:[$(ps_offer 0),$PS_SELL]}"
      ps_open plain; ps_buy plain 20; ps_close plain
      ps_light lit
      # Looking at a wall with brass still lit starts the countdown too.
      ctl look -90 -60 >/dev/null; ctl wait 130 >/dev/null
      ps_seen "looked away: ended" "event=persuade_end entity=$id reason=time"
      ctl wait 210 >/dev/null; ps_dark; ps_light lit-again
      ps_special lit-shut v 0 0
      ps_open lit; ps_special lit-open v 0 -2; ps_special lit-sell v 1 0
      ps_buy lit 18; ps_close lit
      ps_special lit-closed v 0 0
      ps_seen "put back on closing" "event=price_back entity=$id index=0 special=0 ok=true"
      # Put out with the trade open: the discount ends 100 ticks later, in the open trade too.
      ps_open off; ps_special off-open v 0 -2
      ctl command "mistbrn-test off" >/dev/null; ctl wait 50 >/dev/null
      ps_special off-50 v 0 -2
      ctl wait 80 >/dev/null
      ps_special off-130 v 0 0
      ps_close off
      ps_seen "ended by time" "event=persuade_end entity=$id reason=time"
      # Immune for 200 ticks, then persuaded again.
      before="$(ps_lines "event=persuade entity=$id ")"
      ctl look-at 514.5 101.2 512.5 >/dev/null; k_key x 10
      after="$(ps_lines "event=persuade entity=$id ")"
      if (( after == before )); then k_ok "immune right after"; else k_fail "persuaded while immune"; fi
      ctl wait 260 >/dev/null
      data="$({ grep -aE "event=persuade_end entity=$id reason=time" "$sockdir/l$launch_no.log" || true; } | tail -1 | tr ' ' '\n' | sed -n 's/^tick=//p')"
      code="$({ grep -aE "event=persuade entity=$id " "$sockdir/l$launch_no.log" || true; } | tail -1 | tr ' ' '\n' | sed -n 's/^tick=//p')"
      if [[ "$data" =~ ^[0-9]+$ && "$code" =~ ^[0-9]+$ ]] && (( code - data >= 199 && code - data <= 203 )); then
        k_ok "immune for $(( code - data )) ticks"
      else k_fail "persuaded at tick '$code' after the end at '$data', expected 200 later"; fi
      after="$(ps_lines "event=persuade entity=$id ")"
      if (( after == before + 1 )); then k_ok "persuaded again once the immunity ran out"
      else k_fail "$(( after - before )) persuasions after the immunity"; fi
      ps_dark; ps_away v
      ps_try uuid command "data get entity @s UUID" || true
      uuid="$(grep -aom1 '\[I;[^]]*\]' "$dir/$scenario-uuid.json" || true)"
      [[ -n "$uuid" ]] || k_fail "no player UUID"
      ps_seller villager r "$PS_JOB,NoAI:1b,Offers:{Recipes:[$(ps_offer 0)]},Gossips:[{Type:\"major_positive\",Value:20,Target:$uuid}]"
      ps_light reputed
      ps_open reputed; ps_special reputed-open r 0 -6; ps_buy reputed 14; ps_close reputed
      ps_special reputed-closed r 0 -5
      ps_dark; ps_away r
      ps_seller villager d "$PS_JOB,NoAI:1b,Offers:{Recipes:[$(ps_offer 10)]}"
      ps_light demanded
      ps_open demanded; ps_special demanded-open d 0 -3; ps_buy demanded 27; ps_close demanded
      ps_special demanded-closed d 0 0
      ps_dark; ps_away d
      # Death with the trade open.
      ps_seller villager k "$PS_JOB,NoAI:1b,Offers:{Recipes:[$(ps_offer 0)]}"
      ps_light dying
      ps_open dying; ps_special dying-open k 0 -2
      ctl command "kill @s" >/dev/null; ctl wait 20 >/dev/null; ctl respawn >/dev/null; ctl wait 40 >/dev/null
      ps_seen "ended by death" "event=persuade_end entity=$id reason=death"
      ctl command "tp @s 512.5 100 512.5" >/dev/null; ctl wait 20 >/dev/null
      ps_special dying-closed k 0 0
      ps_away k
      # A real portal to the End under the player, with the trade open.
      ps_seller villager e "$PS_JOB,NoAI:1b,Offers:{Recipes:[$(ps_offer 0)]}"
      ps_light crossing
      ps_open crossing; ps_special crossing-open e 0 -2
      ps_portal
      ps_seen "ended by the crossing" "event=persuade_end entity=$id reason=dimension"
      ps_back e crossing villager
      quit_game ;;
    ps2)  # the nodes: 77 bought with the keyboard alone, 78 and 79; the flare; the cap; the map
      ps_setup
      p8_zb_xp 12000
      ctl command "mistbrn-test inject select_zinc_brass" >/dev/null; ctl wait 10 >/dev/null
      # Iron and steel too: the bridge 27 shows only once both its sectors are open.
      ctl command "mistbrn-test credit iron 10000" >/dev/null
      ctl command "mistbrn-test credit steel 10000" >/dev/null
      ctl command "mistbrn-test inject select_zinc_brass" >/dev/null; ctl wait 10 >/dev/null
      p8_buy 77 1
      for code in 72 74; do p8_buy "$code" 1; done
      book_quiet
      book_open ps2-open
      for _ in $(seq 70); do
        ctl key tab tap >/dev/null; ctl wait 4 >/dev/null
        grep -a 'MISTBRN event=book_key ' "$sockdir/l$launch_no.log" | tail -1 | grep -q 'focus=node\.77 ' && break
      done
      book_shot ps2-focus-77
      ctl key enter tap >/dev/null; ctl wait 10 >/dev/null
      book_shot ps2-bought-77
      k_key esc 10
      ps_seller villager v "$PS_JOB,NoAI:1b,Offers:{Recipes:[$(ps_offer 0)]}"
      ps_light lit
      ps_open p30; ps_buy p30 14; ps_close p30
      k_key r 10
      ps_open p40; ps_buy p40 12; ps_close p40
      k_key r 10
      p8_buy 78 1
      ps_open p50; ps_buy p50 10; ps_close p50
      p8_buy 78 2
      ps_open p70; ps_buy p70 6; ps_close p70
      k_key r 10
      ps_open p80; ps_buy p80 4; ps_close p80
      k_key r 10
      # 79: 60 ticks more once put out.
      p8_buy 79 1
      ps_open long; ctl command "mistbrn-test off" >/dev/null
      ctl wait 120 >/dev/null; ps_special long-120 v 0 -14
      ctl wait 80 >/dev/null; ps_special long-200 v 0 0
      ps_buy long 20; ps_close long
      book_open ps2-after
      p8_map_shots ps2-after
      k_key esc 10
      ctl save >/dev/null; quit_game
      report; quit_game
      expect_log 1 'MISTBRN event=purchase node=persuasion rank=1 result=MissingRequirement'
      expect_log 1 'MISTBRN event=purchase node=persuasion rank=1 result=ok'
      expect_log 1 'MISTBRN event=book_key key=Activate repeat=false focus=node\.77 '
      expect 2 report state=active nodes=72:1,74:1,77:1,78:2,79:1 ;;
    ps3)  # a wandering trader: the discount, and nothing left after closing
      ps_setup
      ps_seller wandering_trader w ",NoAI:1b,Offers:{Recipes:[$(ps_offer 0),$PS_SELL]}"
      ps_open plain; ps_buy plain 20; ps_close plain
      ps_light lit
      ps_open lit; ps_special lit-open w 0 -2; ps_special lit-sell w 1 0
      ps_buy lit 18; ps_close lit
      ps_special lit-closed w 0 0
      ps_dark; ctl wait 130 >/dev/null
      ps_open dark; ps_buy dark 20; ps_close dark
      ps_away w
      # The game does not work a trader's prices out again: crossing must not leave it cheap.
      ps_seller wandering_trader p ",NoAI:1b,Offers:{Recipes:[$(ps_offer 0)]}"
      ps_light crossing
      ps_open crossing; ps_special crossing-open p 0 -2
      ps_portal
      ps_back p crossing wandering_trader
      quit_game ;;
    ps4)  # cut (and quit) with the discount written and saved: the next trade charges the full price
      ps_setup
      for kind in villager wandering_trader; do
        tag="cut_$kind"; data=""; [[ "$kind" == villager ]] && data="$PS_JOB"
        ps_seller "$kind" "$tag" "$data,NoAI:1b,Offers:{Recipes:[$(ps_offer 0)]}"
        ps_light "$tag"
        ps_open "$tag"; ps_special "$tag-open" "$tag" 0 -2
        ps_try "$tag-save" save || true
        kill_game; ps_relaunch
        ps_special "$tag-loaded" "$tag" 0 -2
        ps_id "$kind" "$tag-back"
        ps_open "$tag-back"; ps_special "$tag-back" "$tag" 0 0; ps_buy "$tag-back" 20; ps_close "$tag-back"
        # Again, leaving the game by its own menu with the trade open.
        ps_light "$tag-quit"
        ps_open "$tag-quit"; ps_special "$tag-quit" "$tag" 0 -2
        quit_game; ps_relaunch
        # Written down only: the server stops without another pass, so the save may keep it; what
        # must hold is what the next trade charges.
        ps_try "$tag-quit-loaded" command "data get entity @e[tag=$tag,limit=1] Offers.Recipes[0]" || true
        echo "QUIT_LOADED $tag $(grep -aoE 'specialPrice"?: ?-?[0-9]+' "$dir/$scenario-$tag-quit-loaded.json" || echo none)" | tee -a "$dir/report.txt"
        ps_id "$kind" "$tag-quit-back"
        ps_open "$tag-quit-back"; ps_special "$tag-quit-back" "$tag" 0 0; ps_buy "$tag-quit-back" 20; ps_close "$tag-quit-back"
        ps_away "$tag"
      done
      quit_game ;;
    ps5)  # sellers that move and think; offers not rolled before the trade; several purchases in
          # one click
      ps_setup
      ps_seller villager ai "$PS_JOB,Offers:{Recipes:[$(ps_offer 0)]}"
      ps_light ai
      ps_open ai; ps_special ai-open ai 0 -2; ps_buy ai 18
      # A shift click on the result buys until the 64 emeralds run out: three times 18.
      before="$(ps_count emerald)"; after="$(ps_count book)"
      ctl click-gui -1 28 >/dev/null; ctl wait 10 >/dev/null
      p5_screenshot ps5-several
      ctl click-slot 650 shift >/dev/null; ctl wait 10 >/dev/null
      ctl click-slot 600 shift >/dev/null || true; ctl wait 5 >/dev/null
      before=$(( before - $(ps_count emerald) )); after=$(( $(ps_count book) - after ))
      if (( after > 1 && before == 18 * after )); then k_ok "$after books for $before emeralds"
      else k_fail "$after books for $before emeralds at once"; fi
      ps_close ai; ps_special ai-closed ai 0 0
      ps_dark; ps_away ai
      ps_seller villager fresh "$PS_JOB,NoAI:1b"
      ps_light fresh
      ps_open fresh; p5_screenshot ps5-fresh
      ps_seen "a rolled offer was discounted" "event=price entity=$id index=[0-9]+ own=0 special=-[0-9]+ percent=10 ok=true"
      ps_close fresh
      quit_game ;;
    ps6)  # control of the crossing, no brass at any time: whether the game itself lets a seller
          # trade again once the player crossed a portal with the trade open, and after a reload
      ps_setup
      ps_seller villager c "$PS_JOB,NoAI:1b,Offers:{Recipes:[$(ps_offer 0)]}"
      ps_open control; ps_portal
      ctl command "execute in minecraft:overworld run setblock 512 100 512 minecraft:air" >/dev/null
      ctl command "execute in minecraft:overworld run tp @s 512.5 100 512.5" >/dev/null
      ctl wait 40 >/dev/null; ctl wait-for loaded --timeout 120 >/dev/null; ctl wait 40 >/dev/null
      ps_id villager control-back
      ps_try control-back interact-entity "$id" || true
      ctl wait 10 >/dev/null
      if ps_station; then echo "CONTROL opens=yes"; else echo "CONTROL opens=no"; fi | tee -a "$dir/report.txt"
      p5_screenshot ps6-back
      ctl close >/dev/null 2>&1 || true
      ctl save >/dev/null; quit_game; ps_relaunch
      ps_id villager control-reload
      ps_try control-reload interact-entity "$id" || true
      ctl wait 10 >/dev/null
      if ps_station; then echo "RELOADED opens=yes"; else echo "RELOADED opens=no"; fi | tee -a "$dir/report.txt"
      quit_game ;;
    *) return 1 ;;
  esac
}
