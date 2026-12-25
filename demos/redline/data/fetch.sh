#!/usr/bin/env bash
# Rebuilds the two versions of H.R. 3935 (118th Congress) kept in this folder
# from the XML published by the U.S. Government Publishing Office.
set -euo pipefail
cd "$(dirname "$0")"

fetch() {
  curl -fsSL "https://www.govinfo.gov/content/pkg/BILLS-118hr3935$1/xml/BILLS-118hr3935$1.xml" \
    | python3 bill_to_text.py > "hr3935-$2.txt"
}

fetch ih introduced
fetch eh engrossed
