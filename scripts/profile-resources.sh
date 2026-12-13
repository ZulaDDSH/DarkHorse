#!/usr/bin/env bash
set -euo pipefail

DURATION="${1:-15}"
MAX_RAM_MB="${MAX_RAM_MB:-500}"
MAX_CPU_PCT="${MAX_CPU_PCT:-5}"

min_ram=999999
max_ram=0
sum_ram=0
min_cpu=999999
max_cpu=0
sum_cpu=0
count=0

for ((i = 1; i <= DURATION; i++)); do
  sleep 1
  read -r rss_kb cpu_pct < <(
    ps -eo comm=,rss=,%cpu= | awk '
      $1 ~ /^(darkhorse-desktop|agent-desktop|darkhorse|agent-harness|WebKitWebProcess|WebKitNetworkProcess)$/ {
        rss += $2; cpu += $3
      }
      END { printf "%.2f %.2f\n", rss+0, cpu+0 }
    '
  )
  ram_mb=$(awk -v kb="$rss_kb" 'BEGIN { printf "%.2f", kb / 1024.0 }')
  min_ram=$(awk -v a="$min_ram" -v b="$ram_mb" 'BEGIN { print (b < a) ? b : a }')
  max_ram=$(awk -v a="$max_ram" -v b="$ram_mb" 'BEGIN { print (b > a) ? b : a }')
  sum_ram=$(awk -v a="$sum_ram" -v b="$ram_mb" 'BEGIN { print a + b }')

  min_cpu=$(awk -v a="$min_cpu" -v b="$cpu_pct" 'BEGIN { print (b < a) ? b : a }')
  max_cpu=$(awk -v a="$max_cpu" -v b="$cpu_pct" 'BEGIN { print (b > a) ? b : a }')
  sum_cpu=$(awk -v a="$sum_cpu" -v b="$cpu_pct" 'BEGIN { print a + b }')
  count=$((count + 1))
done

avg_ram=$(awk -v s="$sum_ram" -v c="$count" 'BEGIN { printf "%.2f", (c > 0) ? s / c : 0 }')
avg_cpu=$(awk -v s="$sum_cpu" -v c="$count" 'BEGIN { printf "%.2f", (c > 0) ? s / c : 0 }')

printf "\n=== DarkHorse Resource Profile (%ss) ===\n" "$DURATION"
printf "%-24s %10s %10s %10s\n" "Metric" "Min" "Avg" "Peak"
printf "%-24s %10s %10s %10s\n" "DarkHorse RAM (MB)" "$min_ram" "$avg_ram" "$max_ram"
printf "%-24s %10s %10s %10s\n" "DarkHorse CPU (%%)" "$min_cpu" "$avg_cpu" "$max_cpu"
printf "\n"

fail=0
if awk -v peak="$max_ram" -v lim="$MAX_RAM_MB" 'BEGIN { exit !(peak > lim) }'; then
  echo "FAIL: Peak DarkHorse RAM ${max_ram} MB exceeds ${MAX_RAM_MB} MB" >&2
  fail=1
fi
if awk -v avg="$avg_cpu" -v lim="$MAX_CPU_PCT" 'BEGIN { exit !(avg > lim) }'; then
  echo "FAIL: Avg DarkHorse CPU ${avg_cpu}% exceeds ${MAX_CPU_PCT}%" >&2
  fail=1
fi
if [ "$fail" -ne 0 ]; then
  exit 1
fi
echo "PASS: RAM peak ${max_ram} MB <= ${MAX_RAM_MB} MB, CPU avg ${avg_cpu}% <= ${MAX_CPU_PCT}%"
