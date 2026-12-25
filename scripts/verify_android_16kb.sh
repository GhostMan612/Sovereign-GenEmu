#!/usr/bin/env bash
set -euo pipefail

SO_DIR="${1:-frontends/android/app/src/main/jniLibs}"
READELF="${READELF:-llvm-readelf}"
command -v "$READELF" >/dev/null 2>&1 || READELF="readelf"

FOUND=0
while IFS= read -r -d '' so_file; do
  FOUND=1
  echo "Checking 16 KB ELF alignment: $so_file"
  ALIGN_LINES=$("$READELF" -l "$so_file" | awk '$1 == "LOAD" { print $NF }')
  for align in $ALIGN_LINES; do
    if [[ "$align" != "0x4000" && "$align" != "0x10000" ]]; then
      echo "FAIL: $so_file has LOAD segment alignment $align (expected 0x4000 / 16 KB)"
      exit 1
    fi
  done
done < <(find "$SO_DIR" -type f -name '*.so' -print0)

if [[ "$FOUND" -eq 0 ]]; then
  echo "ERROR: No .so files found under $SO_DIR"
  exit 1
fi
echo "PASS: All .so libraries are 16 KB ELF page-aligned."
