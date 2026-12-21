#!/bin/bash
# Looks through every file of the repository for what must not be in a public one: names of other
# editors, Cyrillic letters, flags, e-mail addresses, home folders of people and private addresses.
#
#   packaging/check-names.sh
#
# It prints what it finds and fails when there is anything. CONTRIBUTING.md says why. New files count
# too, even before git knows them; what .gitignore names does not.
set -uo pipefail
cd "$(dirname "$0")/.."

found=0

# look TITLE FINE PATTERN...   prints every place the pattern matches, unless FINE matches it too. What
# comes after the pattern is for git grep, such as files to leave out.
look() {
  local what=$1 fine=$2 lines
  shift 2
  # Byte by byte: the patterns are the same whatever the language of the computer is. 1 means that
  # nothing matches, more that git could not look, which must not pass as nothing found.
  lines=$(LC_ALL=C git grep --untracked -nIoE "$@")
  [ $? -le 1 ] || exit 2
  lines=$(printf %s "$lines" | LC_ALL=C grep -vE "$fine")
  [ -n "$lines" ] || return 0
  found=1
  printf '\n%s:\n%s\n' "$what" "$lines" | cut -c1-200
}

# Names of products and of their best known features. Each has a "+" in it, which is taken out below:
# this file would find itself otherwise. Names that are everyday words are left to the reader.
# The first ones count wherever they stand, the others only as a word of their own.
anywhere='
  su+blime  go+.?to.?any+thing  package.con+trol  vscod+ium  visual.stu+dio.code  wind+surf  note+pad
  ultra+edit  em+acs  gv+im  nv+im  neov+im  text+mate  tm+language  bb+edit  cot+editor  text+adept
  intel+lij  py+charm  web+storm  php+storm  ruby+mine  rust+rover  kak+oune  gea+ny
'
as_words='
  li+me.?text  vs.?co+de[a-z]*  v+i  v+im[a-z]*  go+land  cl+ion  z+ed  la+pce  ge+dit  ka+te  light.+table
'
either() { tr -d + <<<"$1" | xargs | tr ' ' '|'; }
names="$(either "$anywhere")|(^|[^a-z0-9])($(either "$as_words"))([^a-z]|\$)"
nothing='^$'

# The names of those whose keys a key scheme has are fine where the schemes are: in their files, in the code
# that lists them, in the document that shows them, and in tests.
schemes="([Vv][Ss].?[Cc][Oo][Dd][Ee]|[Vv]isual.[Ss]tu[d]io.[Cc]ode|[Ss]u[b]lime|[Vv][Ii][Mm]?)"
places='crates/config/data/keys/[a-z-]*\.jsonc|crates/config/src/(keys|settings/choices)\.rs|docs/keys\.md'
places+='|crates/(config|engine|ui)/tests/.*\.rs'
# The manual's pages about the schemes, and what it knows of the app: its menus and the keys of each scheme.
places+='|site/data/app\.json|site/pages/(key-schemes|modal|reference/keys|settings/keys)\.md'
# Everywhere else that speaks of the schemes, only in a line that names all three.
texts='README.md CHANGELOG.md CONTRIBUTING.md crates/engine/help.md docs/commands.md'
texts+=' crates/config/data/settings.jsonc crates/config/data/pages.jsonc'
texts+=' site/pages/index.md site/pages/reference/licence.md'
together=$(git grep --untracked -niE 'vs.?co[d]e.*su[b]lime.*v[i]m' -- $texts | cut -d: -f1,2 | paste -sd'|' -)
fine="^(($places):[0-9]+|$together):.?$schemes.?\$"
# One scheme has modes, which are a part of the program: a crate, the code around it, and its settings.
modes='crates/v[i]m/.*|crates/(config|engine|ui)/(src|data|tests)/.*|docs/(commands|architecture)\.md|[a-z/]*Cargo\.(toml|lock)'
fine+="|^($modes):[0-9]+:.?[Vv][Ii][Mm][A-Za-z]*.?\$"
# Its cases are keys, which may spell a name: v, then i and a bracket, selects inside the brackets.
fine+='|^crates/v[i]m/tests/(cases/[a-z]+\.jsonl|cover_cases\.py):[0-9]+:'
# The search by meaning has a list of everyday words and their parts.
fine+='|^crates/meaning/data/words\.txt:[0-9]+:#?(k[a]te|v[i]|v[i]mes|z[e]d)$'
look 'Names of other editors' "$fine" -i "$names"

wrong=$(git ls-files --cached --others --exclude-standard | LC_ALL=C grep -iE "$names" \
  | grep -vE '^crates/(config/data/keys/(vsco[d]e|su[b]lime|v[i]m)-(mac|other)\.jsonc|v[i]m/[A-Za-z_/]+\.[a-z]+|(engine|ui)/(src|tests)/v[i]m(/[a-z_]+)?\.rs)$')
if [ -n "$wrong" ]; then
  found=1
  printf '\nFiles named after other editors:\n%s\n' "$wrong"
fi

look 'Cyrillic letters (write them as \u{...})' "$nothing" $'[\xd0-\xd3][\x80-\xbf]|\xd4[\x80-\xaf]'
# The letters that make the flags of countries, and the signs with a flag on them.
look 'Flags (write them as \u{...})' "$nothing" $'\xf0\x9f(\x87[\xa6-\xbf]|\x8f[\x81\xb3\xb4]|\x8e\x8c|\x9a\xa9)|\xe2\x9a[\x90\x91]'

# Copyright lines keep the addresses they came with. example.com and the names below it are kept for
# examples. A line break in a string and a decorator after it look like one: \n@app.route.
look 'E-mail addresses' '@([A-Za-z0-9-]+\.)*example\.(com|org|net)$|\\n@' '\\?[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,}' \
  -- ':!NOTICE' ':!THIRD-PARTY.md' ':!LICENSE-*' ':!assets/fonts/OFL-*' ':!packaging/licence-texts/*/*/*' ':!Cargo.lock' \
  ':!crates/v[i]m/tests/cases/*.jsonl'
look 'Home folders of people' '(/|\\)([Mm]e|you|name|somebody|builder|runner|Shared|Public)$' \
  '(/home/|/Users/|Users\\+)[A-Za-z0-9][A-Za-z0-9._-]*'
look 'Private addresses' "$nothing" \
  '(^|[^0-9.])(10\.[0-9]{1,3}|192\.168|172\.(1[6-9]|2[0-9]|3[01]))\.[0-9]{1,3}\.[0-9]{1,3}(\.?[^0-9.]|\.?$)'

if [ "$found" -ne 0 ]; then
  printf '\ncheck-names.sh: this has to change\n' >&2
  exit 1
fi
echo "check-names.sh: nothing found"
