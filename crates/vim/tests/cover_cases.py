#!/usr/bin/env python3
"""Writes cases/cover.jsonl without the answers of the real Vim, which the test `answer_cases` asks for:

    python3 tests/cover_cases.py
    ONLY=cover.jsonl cargo test -p notebrace-vim --test compare -- --ignored answer_cases
"""
import json
import os
import re

NAMES = {'<Up>': '\uf700', '<Down>': '\uf701', '<Left>': '\uf702', '<Right>': '\uf703', '<Del>': '\uf728',
         '<Home>': '\uf729', '<End>': '\uf72b', '<PageUp>': '\uf72c', '<PageDown>': '\uf72d', '<BS>': '\uf7ff',
         '<Esc>': '\x1b', '<CR>': '\r', '<Insert>': '\uf727'}


def K(keys):
    """Keys as they are written here: <C-r> for Ctrl-R, <Up> for a named key, \\n and \\t for Ctrl-J and Tab."""
    keys = re.sub(r'<C-(.)>', lambda m: chr(ord(m[1].upper()) ^ 64), keys)
    for name, key in NAMES.items():
        keys = keys.replace(name, key)
    return keys.replace('\\n', '\n').replace('\\t', '\t')


out = []
def add(text, line, col, *ks, o='', raw=False):
    for k in ks:
        # Raw keys keep a backslash in front of n and t.
        c = {'t': text, 'c': [line, col], 'k': K(k.replace('\\n', '\0n').replace('\\t', '\0t')).replace('\0', '\\') if raw else K(k)}
        if o:
            c['o'] = o
        out.append(c)

T1 = "foo bar foo\nbar foo bar\nFoo BAR foo"
T2 = "aaa ab abc abcd\nx1 y22 z333 Q\n\tab\tcd\nend"
# patterns
for p in [r'[abc]d', r'[^a ]b', r'[a-c]\{3}', r'[[:digit:]]\+', r'[[:upper:]]', r'[[:alpha:]][[:digit:]]', r'[[:space:]]z',
          r'[[:blank:]]c', r'[[:alnum:]]\{4}', r'[[:lower:]]\{4}', r'[[:punct:]]', r'[[:xdigit:]]\{3}', r'[[:foo:]]', r'[\t]',
          r'[]a]b', r'[a-]b', r'[\]]', r'[\\]', r'[\-]', r'[^\n]x', r'[z-a]', r'x[', r'[\n]', r'[\d]', r'[\e]', r'[^]a]',
          r'a\{2}', r'a\{2,}', r'a\{,2}b', r'a\{-1,}', r'a\{3,1}', r'b\{x}', r'a\{', r'ab\{1}', r'a\{-}b', r'b\{2\}',
          r'\(ab\)\@<=c', r'\(a\)\@<!b', r'a\(b\)\@=', r'a\(c\)\@!', r'\(a*\)\@>b', r'a\@x', r'\(a\)\@1<=b', r'b\@<=c',
          r'\%(ab\)\+', r'\%x', r'\%(a', r'a\_sb', r'b\_.x', r'\_[ab]\{3}', r'\_x', r'\_s\+x', r'\_[^a]\{4}', r'\_^x',
          r'\vab+', r'\v(a|b)c', r'\v<ab>', r'\v\d{2}', r'\mab*', r'\Ma*', r'\Va*', r'\V\^aaa', r'\Vcd\$', r'\Mab*c',
          r'\cAB', r'\CAb', r'AB\c', r'\t', r'\x\x\x', r'\o\o', r'\h\d', r'\l\+', r'\u', r'\a\{2}1', r'\d\d', r'\D\d',
          r'\w\W', r'\s\S', r'\X', r'\O', r'\H', r'\L', r'\U', r'\A', r'\i', r'\k', r'\f', r'\p', r'\(a', r'a\)', r'*a',
          r'a**', r'a\{2}*', r'\1', r'\(a\)\1', r'\(b\)\(c\)\2', r'ab\zscd', r'ab\zecd', r'b\zs', r'\zsab\zec',
          r'a\|b', r'\(z\|y\)\d', r'\%[abc]', r'\%^', r'\%$', r'\%V', r'\%5l', r'\%3c', r'\n\t', r'd\n', r'^\t',
          r'$', r'^', r'\<a', r'c\>', r'\<\>', r'a\+', r'a\=b', r'a\?b', r'~', r'\~', r'a.c', r'\.', r'[.]', r'\/',
          r'\e', r'\r', r'\b', r'\%d97', r'\%x61', r'\%u0061', r'\%[', r'\{2}', r'\@=', r'\=', r'\+', r'\%(\)', r'\(\)']:
    add(T2, 1, 0, '/' + p + '<CR>')
for p in [r'[abc]d', r'a\{2}', r'\(b\)\@<=c', r'\_s', r'\v(a|b)c', r'[[:digit:]]', r'\%(ab\)']:
    add(T2, 4, 2, '?' + p + '<CR>')
    add(T2, 1, 0, ':%s/' + p.replace('/', '\\/') + '/<&>/g<CR>')
add(T2, 2, 0, '/\\(1\\|22\\)\\@<= <CR>', 'd/[0-9]\\+/<CR>', 'c/\\_s<CR>x<Esc>', 'y/b\\zsc<CR>P')
# replacement items
for r in [r'\t', r'\u&', r'\U&x\E!', r'\L&\eY', r'\l&', r'\U\1\l', r'\u\L&', r'\=1', r'\0', r'\9', r'\&', r'~', r'\~',
          r'\n', r'\r', r'a\\b', r'\L\uX&']:
    add(T1, 1, 0, ':s/\\(F\\?o\\)o/' + r + '/<CR>', ':%s/\\(o\\)\\(o\\)/' + r + '/g<CR>')
for f in ['gx', 'i', 'I', 'n', '&', 'gg', 'e', 'gi', 'c', '#', 'gc']:
    add(T1, 1, 0, ':s/O/0/' + f + '<CR>')
add(T1, 1, 0, ':s/o/0/g 3<CR>', ':s/o/0/ x<CR>', ':s/o\\n/0/<CR>', ':s#o#\\##<CR>', ':s/o/0/|s/a/b/<CR>', ':s/x\\|/-/g<CR>')
add(T1, 1, 0, ':%s/foo/X/gc<CR>yy', ':%s/foo/X/gc<CR>nq', ':%s/foo/X/gc<CR>l', ':%s/foo/X/gc<CR>ny<Esc>', ':%s/foo/X/gc<CR><C-e>a',
    ':%s/foo/X/gc<CR>y<C-y>q', ':%s/o/0/gc<CR>ynyx<Esc>u')
# command line
for k in [':abc<Left>x', ':abc<Home>x', ':abc<Left><Left><End>x', ':abc<Left><Del>', ':abc<Left><Right>x', ':ab cd<C-w>',
          ':ab cd  <C-w>', ':ab.cd<C-w>', ':abc<C-u>', ':abc<Left><C-u>', ':abc<BS>', ':ab<Left><Left><BS>', ':<BS>',
          ':ab<Home><Del>', ':ab<End><Del>', ':ab<Right>x', ':a<Home><Left>x', ':é<Left>x', ':aé<BS>', ':a<C-v>', ':a<Tab>b',
          'yiw:<C-r>"', 'yy:<C-r>"', 'yj:<C-r>"', '"ayiw:x<C-r>ay', ':<C-r>b', ':<C-r><Esc>x', 'yiw/<C-r>"<CR>',
          ':s/o/0/<CR>:<Up>', ':s/o/0/<CR>:s/x/y/<CR>:<Up><Up>', ':s/o/0/<CR>:s/x/y/<CR>:s/o<Up>', ':s/o/0/<CR>:<Up><Down>',
          ':s/o/0/<CR>:<Up><Up><Down>', '/foo<CR>/<Up>', '/foo<CR>:<Up>', ':s/o/0/<CR>:<Up>x', ':s/o/0/<CR>:<Up><Left>x',
          ':s/o/0/<CR>:s/o/0/<CR>:<Up><Up>', '/foo<CR>/bar<CR>?<Up><Up><CR>', ':s/o/0/<CR>:<Down>', ':x<Up>', '/b<CR>/<Up><CR>',
          '3:', '1:', '2:s/o/0/<CR>', '3:<Esc>', 'v:', 'V:<C-u>', '2:<BS><BS><BS><BS><BS><BS>', 'd:<Esc>', 'y:<Esc>']:
    add(T1, 1, 4, k)
# %
TP = "int main(void) {\n  /* a (comment) */\n  if (a[1] == '(') { b = \"x)\"; }\n  c = '\\''; d = ('\\(');\n  return (0);\n}"
for line, col in [(1, 0), (2, 2), (2, 3), (2, 16), (2, 17), (2, 7), (3, 5), (3, 2), (3, 19), (4, 6), (4, 16), (4, 18), (5, 9), (6, 0)]:
    add(TP, line, col, '%', 'd%', 'v%')
TM = "/* one\n   two */ x\na /* b */ c\n*/ end\nf /* g"
for line, col in [(1, 0), (1, 1), (2, 6), (2, 5), (3, 2), (3, 3), (3, 7), (3, 6), (4, 0), (4, 1), (5, 2), (5, 3)]:
    add(TM, line, col, '%')
TC = "#if A\nx\n  #else\ny\n# endif\nz\n#ifdef B\n#if C\n#elif D\n#endif\n#endif\n#define E\nw"
for line, col in [(1, 0), (1, 3), (3, 2), (3, 0), (5, 0), (7, 0), (8, 0), (9, 0), (10, 0), (11, 0), (12, 0), (2, 0)]:
    add(TC, line, col, '%', 'd%')
TQ = "a = (\"(\" + x) \\\nb = [')' \\\n  ]\nc = '\\'' (y)\nd = \"\\\"(\" )"
for line, col in [(1, 4), (1, 6), (1, 12), (2, 4), (3, 2), (4, 9), (5, 4), (5, 9), (2, 6)]:
    add(TQ, line, col, '%', 'di(', 'da[', 'ci"x<Esc>')
# text objects
TO = "one two three four\n\nfive six (seven [eight] nine) ten\n  'q1' \"q2\" `q3` \"a\\\"b\"\n\npara one\npara two\n\nlast para"
for line, col in [(1, 4), (1, 0), (1, 17), (3, 12), (3, 18), (4, 3), (4, 9), (4, 17), (4, 22), (6, 2), (7, 0), (9, 5), (2, 0)]:
    add(TO, line, col, 'd2aw', 'v3iw', 'c2ipx<Esc>', 'y2a(P', 'vawaw', 'viwiw', 'vipip', 'vapap', 'dap', 'v2ap',
        'di"', 'da\'', 'vi"i"', 'va`', 'ci"x<Esc>', 'v2i(', 'vi[i(', 'va(a(', 'diW', 'daW', 'd3aW', 'vEaw', 'v{ip', 'vkip',
        'vjiw', 'vbaw', 'vhaw', 'Vip', 'Vap', '\x16ap', 'vi<', 'yiwviw', 'v3aw', 'd5iw', 'vjap', 'vkap', 'd2ap', 'y2i"')
TT = "<div><p>one <b>two</b></p>\n  <div class=\"x\">three</div>\n</div><br/>\n<a>\n</a><i>x</I>\n<ul><li>a<li>b</ul>"
for line, col in [(1, 0), (1, 6), (1, 14), (1, 17), (2, 3), (2, 17), (3, 0), (3, 7), (4, 1), (5, 0), (5, 6), (6, 5), (6, 12)]:
    add(TT, line, col, 'dit', 'dat', 'd2it', 'v2at', 'vatat', 'vitit', 'vit', 'cit<Esc>', 'yat', 'vjit', 'vkat', 'v$it', 'vhit',
        'vlat', 'V2it', '3vit', 'd3at')
# numbers
TN = "1 -2 0x0f 007 99\nrow 9 col 10\n0b101 x-1 0XFF 0B11\n0x 0xg 0b2 18446744073709551615 -0x10\n0xFFFFFFFFFFFFFFFF 0b0 9-"
for line, col in [(1, 0), (1, 2), (1, 5), (1, 10), (1, 14), (2, 0), (3, 0), (3, 6), (3, 10), (3, 15), (4, 0), (4, 3), (4, 7), (4, 11),
                  (4, 32), (5, 0), (5, 19), (5, 23), (3, 1), (3, 12), (3, 17)]:
    add(TN, line, col, '\x01', '\x18', '5\x01', '20\x18', '\x01\x01', '\x01.', '\x01u')
add(TN, 1, 0, 'vj\x01', 'vjj\x18', 'Vj3\x01', '\x16jj\x01', 'vG\x01', 'v$\x01', 'v3e\x18')
# blocks over tabs
TB = "\tab\tcd\nx\tyz\n  \tq\nabcdefghijkl\n"
for line, col in [(1, 0), (1, 1), (2, 1), (2, 0), (4, 2), (4, 5)]:
    add(TB, line, col, '\x16jIX<Esc>', '\x16jAX<Esc>', '\x16jlAX<Esc>', '\x16j$AX<Esc>', '\x16jjIX<Esc>', '\x16jjlcX<Esc>',
        '\x16jd', '\x16jy$p', '\x16jyP', '\x16jj>', '\x16jj<', '\x16jrx', '\x16jo3lAX<Esc>', '\x16jjhIX<Esc>', 'l\x16jjAX<Esc>',
        '\x16kIX<Esc>', '\x16jJ', '\x16j~', '\x16jjp', '\x16jyjP', '\x16jy3jp')
add(TB, 2, 1, '\x16jy0P', '\x16jy$P', '\x16jy3lp', 'k\x16jyj$p', '\x16jjyggP', 'kk\x16yjjp')
# moves
add(T1, 2, 0, 'd<BS>', 'c<BS>x<Esc>', 'd2<BS>', '$d<Space>', '$d2<Space>', '$c<Space>x<Esc>', 'y<BS>P', '101%', '100%', 'f<Left>',
    't<Esc>', 'r<Esc>', 'r<Left>', '5rx', '$3rx', 'vr<Esc>', 'vr<Left>', '\x16jr<Esc>', 'v\x0f', 'v\t', 'gg\x0f', 'G\x0f\t',
    '\x01', 'g\x01', 'ma\'a', 'mA\'A', 'dmx', 'm<Esc>', 'm1', "'<Esc>", "'1", 'd`a', "y'a", 'qaq@a', '@@', 'q1', '@1', 'q<Esc>',
    'qaxq3@a', 'qAxq@a', 'qaq"ap', 'qa:s/o/0/<CR>q@a', 'qa/o<CR>q@a', 'qaixy<Esc>q@a', 'qaa<C-o>xq@a', '"Ayy"ap', '"Ayw"aP')
# many jumps
add(T1, 1, 0, 'Ggg' * 52 + '\x0f\x0f\x0f', 'Ggg' * 52 + '\x0f' * 60, 'Ggg' * 52 + '``')
# words of other scripts
TW = "a\u00a0b c\u3000d x\u2014y 1\u20ac2 \u00abq\u00bb \u00b0C\nx\u00b2\u00b3y z\u2081\u2082w \u2801\u2802 \u3042\u3044 \u30a2\u30a4 \uac00\uac01 \U0001f600\U0001f601 \u4e00\u4e01\na\u3001b\uff01c \u2070\u2074 a_b x\u02b0y"
for line, col in [(1, 0), (1, 4), (2, 0), (2, 8), (3, 0)]:
    add(TW, line, col, 'w', '3w', '5w', 'e', '4e', 'b', 'W', 'E', 'ge', 'diw', 'daw', 'ciwx<Esc>', 'yiwP', '*', '#', 'vaw', '$b', '$3b', '$ge')
# put of blocks and lines
TPUT = "ab\tcd\nxy\n\tz\n"
for line, col in [(1, 0), (1, 1), (1, 3), (2, 1), (3, 0), (3, 1)]:
    add(TPUT, line, col, '\x16jy$p', 'l\x16jyP', '\x16jyjp', '\x16jy$Gp', '\x16yjj$p', '\x16lyjp', 'yyjp', 'yyGp', 'yjGP', 'ylGp',
        '\x16jyG$p', '\x16jy3p', 'yiwGp', '\x16jjyp', '\x16jjy$p')
add("abc\ndef\n", 1, 0, 'yjGp', 'yjGP', 'yyGp', '\x16jlyGp', '\x16jlyG$p', 'yiwGp', 'Gyy\x16kp')
# Ctrl-J, Ctrl-T and other keys while typing
add(T1, 1, 3, 'ix\ny<Esc>', 'a\n\n<Esc>u', 'ox\ny<Esc>.', 'Rx\ny<Esc>', 'i<C-t>x<Esc>', 'i<C-d>x<Esc>', 'A<C-o>0x<Esc>',
    'i<C-r>x', 'i<C-r>=', 'i<C-r>_x<Esc>')
add(T2, 3, 2, 'i<C-w>x<Esc>', 'a<C-w><C-w>x<Esc>', 'A<C-u>x<Esc>', 'i<BS><BS><BS>x<Esc>', 'R<BS><BS>x<Esc>', 'R<C-w>x<Esc>',
    'ix<C-w><C-w><C-w>y<Esc>', 'Ax<Left><C-w>y<Esc>', 'Ax<C-o>h<C-w>y<Esc>')
# scrolls and windows
TL = '\n'.join('line %d' % n for n in range(1, 61))
add(TL, 30, 0, '\x04', '\x15', '5\x04', '\x04\x04', '\x06', '\x02', '2\x06', 'G\x06', 'gg\x02', 'zt', 'zz', 'zb', '10zt', '40zb',
    'H', 'L', 'M', '3H', '3L', 'dL', 'dH', 'yM', 'G\x04', 'gg\x15', '\x04\x15', '<PageDown>', '<PageUp>')
# What was left after the cases above.
T3 = "foo bar foo\nbar foo bar\nFoo BAR foo\n\tab\tcd\nend"
add("99999999999999999999 x", 1, 0, '<C-a>', '<C-x>')
add(T3, 1, 0, ':s/o/0/gc<CR>zy', ':%s/o/0/gc<CR><Left>nq', ':s/o/\\t/<CR>', ':s/o/a\\tb/g<CR>', raw=True)
for p in [r'\t', r'[\t]', r'[\n]', r'[^\n]', r'[\r]', r'[\b]', r'[\e]', r'a[\n]b', r'[^\na]b', r'b\nF', r'\_[\t]']:
    add(T3, 1, 0, '/' + p + '<CR>', raw=True)
for p in [r'a\(b\zec\)', r'\(o\zeo\)', r'd$\c', r'd$\C', r'o$\|Q', r'o$\)', r'a$b', r'r$\nF', r'\V\[ab]', r'\Va[b', r'a\[b', r'\Vb\[/]']:
    add(T3, 1, 0, '/' + p + '<CR>', raw=True)
TPA = 'f("a(\\\nb)", c)\nx = \'(\\\n\' (y)\nz'
# The other places are in "What is different".
for line, col in [(1, 1), (1, 4), (3, 4), (4, 0), (4, 3)]:
    add(TPA, line, col, '%', 'd%', 'di(')
add("x (a (bc) d) y\nf {\n  a\n}\n", 1, 6, 'vi(i(', 'va(a(', 'vi(i(i(', 'v2i(i(')
add("x (a (bc) d) y\nf {\n  a\n}\n", 3, 2, 'di{', 'ci{x<Esc>', 'yi{P', 'vi{d', 'da{', 'vi{i{')
add("ab cd ef", 1, 1, 'vhaw', 'vhiw', 'vh2aw', 'vh3iw', 'vhbaw', 'v0iw', 'lvhhaw')
add("ab cd ef\n\ngh", 3, 1, 'vkkaw', 'vkiw', 'vk2aw', 'v3kaw')
T5 = "one\ntwo\nthree\nfour\nfive\n"
add(T5, 1, 0, '3Vd', '3Vy', 'vj<Esc>vlgv', 'Vj<Esc>vgvd', ':3d<CR>u<C-r>', ':3s/e/x/<CR>u<C-r>', 'jj:1d<CR>u<C-r>',
    '<Tab>', '5<C-o>', '"ayw"Ayy"ap', '"ayy"Ayw"ap', '"ayw"Ayw"ap', '"ayy"Ayy"ap', 'qaxqqAlq@a', 'qaxqqAjq2@a', '3J.', '3Ju.', 'J2.')
add("abcdef\nab\nabcdefgh\n", 1, 3, '<C-v>jj>', '<C-v>jj<', '<C-v>jj$>', '<C-v>j3>', 'l<C-v>jj2<')
add("a\t\tb\na       b\nab      c\n", 1, 1, '<C-v>j<', '<C-v>jj3<', 'l<C-v>j<', '<C-v>jj$<', '<C-v>jj9<')
add("abc\nxyz\n\u65e5\u672c", 1, 0, '<C-v>jyjp', '<C-v>jyjP', '<C-v>jy$jp')
add("abc\ndef\nghi\nxy", 1, 0, '<C-v>jjyGp', '<C-v>jjlyGp', '<C-v>jj$yGp', 'yl<C-v>jjp')
add("abc\n\tx\nab", 1, 1, 'yl<C-v>jjp', 'yl<C-v>jjP', 'yiw<C-v>jjp')
for t in ["a\nb", "a\nb\nc", "\na\nb"]:
    add(t, 2, 0, 'ylVGp', 'yyVGp', 'yjVGp', 'yyVGP', 'ylggVGp', 'yyggVGp', 'ykVGp', 'yyggVGP')
add("ix\nyz\n", 1, 0, 'vj"ay@a<Esc>', 'vj"ay@au', 'vj"ay2@a<Esc>')
add("\t    x\n", 1, 2, 'i<C-d>x<Esc>', 'i<C-t>x<Esc>', 'a<C-d><C-d>x<Esc>')
add("\t    x\n", 1, 1, 'i<C-d>x<Esc>', 'i<C-t>x<Esc>')
add("    \tx\n", 1, 3, 'i<C-d>x<Esc>', 'i<C-t>x<Esc>')
# Tags as the patterns of the real one find them.
add("<ul>\n  <li>one</li>\n  <lo</li>\n</ul>", 3, 3, 'vat', 'dat', 'vit')
add("<ul>\n  <li>one</li>\n  <li>two</li>\n</ul>", 1, 3, 'r<CR>cit<C-o>w', 'r<CR>citx<Esc>', 'r<CR>dat')
add("<li\nx</li>", 2, 0, 'vat', 'vit', 'dat')
add("<a <a>>x</a>", 1, 7, 'vat', 'vit')
add("<a >>x</a>", 1, 5, 'vit', 'vat')
add("a<<b>x</<b>", 1, 5, 'vat', 'vit')
add("<a>x</a >", 1, 3, 'vat', 'dit')
add("<a>x</A>", 1, 3, 'vat', 'vit')
add("<a\n b>x\n</a>", 2, 3, 'vit', 'vat', 'dit')
add("<a/ >x</a>", 1, 5, 'vat')
add('<a b=">">x</a>', 1, 9, 'vat', 'vit', 'dit')
add("<a b='>'>x</a>", 1, 9, 'vit', 'dit')
add('<b><a\n/>x</a></b>', 2, 2, 'vat', 'vit')
add("<a-><a->x</a-></a->", 1, 8, 'vat', 'v2at')
add("<a>x</a>", 1, 1, 'vat', 'vit', 'v2at')
add("<a\t\n>x</a>", 2, 1, 'vit', 'vat')
add("x <a>y</a>", 1, 0, 'vit', 'dat')
# The end of a selection replaced over a tab and wide letters.
add("\u65e5\u672c text\t\u6f22\u5b57 more\nplain", 1, 0, 'Vrx', 'v$hrx', 'v2Erx', 'vtmrx')
add("ab\tcd\u00e9f\nplain", 1, 0, 'vterx', 'v$hrx')
# 0 and ^ before Ctrl-D take all of the indentation away; ^ brings it back in the next line with autoindent.
add("foo bar foo\nbar foo bar\nFoo BAR foo", 2, 5, 'o  c3^<C-d><Esc>', 'o    x0<C-d><Esc>', 'o\t\tx^<C-d>y<Esc>',
    'o\t\t0<C-d>y<Esc>.', 'o\t\t0<C-d>y<Esc>u', 'o\t0<BS><C-d>y<Esc>', 'R\t0<C-d>y<Esc>', 'R  ^<C-d><BS><BS><Esc>', '3a ^<C-d>x<Esc>')
add("\t\tab\ncd", 1, 3, 'a^<C-d>x<CR>y<Esc>', 'A^<C-d><CR>y<Esc>', 'o\t^<C-d>x<CR>y<Esc>', 'A^<C-d><Esc>jA<CR>x<Esc>',
    'A^<C-d> <CR>y<Esc>', 'A^<C-d><CR><CR>y<Esc>', 'A^<C-d><CR>y<Esc>.', 'A^<C-d><Esc>jR<CR>x<Esc>', 'R^<C-d><CR>y<Esc>', o='ai')
# A block that grew by part of a character after Delete.
add("foo bar foo\nbar foo bar\nFoo BAR foo", 1, 0, '<C-v>$3I\u00e9<Del><Esc>', '<C-v>jI\u00e9<Del><Esc>', '<C-v>jA\u00e9<Del><Esc>')
# Space after an operator at the end of a line takes the line break as one more character.
add("ab\ncd\nef", 1, 1, 'd ', 'd2 ', 'd3 ', 'c2 x<Esc>', 'y2 P', 'd4 ')
# Ctrl-O where the only jump is the line of the cursor.
add("one\ntwo\nthree\nfour\nfive\n", 1, 0, 'G4k<C-o>x', 'G4k<C-o><C-o>x', 'G4k2<C-o>x')
# A recording that is played begins no recording.
add("qbxq\nabc", 1, 0, '"ay$j@a', '"ay$j@a@b', '"ay$j@ax')
# After `a` for all, :s with c puts the cursor where it does without c.
add("  ab\n  cb", 1, 0, ':%s/b/x/c<CR>a', ':%s/b/x/c<CR>na', ':%s/b/x/c<CR>yy')
# Enter with autoindent takes the blanks after the cursor away, also when `.` does it again.
add("ab\ncd ef\ngh", 2, 0, 'cw<BS><CR><Esc>.', 'cw<BS><CR><Esc>3.', 'cw<BS><CR><Esc>j.', 'A  <Left><CR><Esc>.', o='ai')
# What random keys seldom reach: f again by ., blocks over wide letters, words at the end, puts over all.
add("xa1a2a3a4a", 1, 0, 'dfa.', 'dfa.;x', 'dta;.', 'cfax<Esc>.;x', 'dfa2.;x')
add("abc\n\u65e5\u672c\nabc", 1, 1, '<C-v>jjIx<Esc>', '<C-v>jjAx<Esc>', '<C-v>jjlIx<Esc>')
add("ab cd", 1, 4, 'e', 'de', 'E', 'vee', 'v2aw', 'vaw')
add("ab \n\ncd ef", 1, 1, 'v2aw', 'v3aw', 'vawaw', 'd2aw', 'v2iw')
add('a "b" c\nd', 1, 4, 'va"', 'di"')
add("ab\ncd\n\nef", 4, 0, 'vipip', 'vapap', 'v2ap')
add("ab", 1, 1, 'yyVp', 'yyVP', 'ylVp')
add("ab\ncd", 2, 0, 'yyggVp', 'yykVp')
# Ctrl-W with a count waits for one more key after g.
add("one two three\nfour, five. six\n\nseven", 3, 0, 'c3n<C-w>3gv', 'vj<Esc><C-w>3gx', 'vj<Esc><C-w>2<C-g>x')

# Not in the list, or in "What is different" of the README.
UNKNOWN = [r'\_^', r'\i', r'\k', r'\f', r'\p', r'\%[', r'\%$', r'\%3c', r'\%d', r'\%x', r'\%u', r'\%5l', r'\%V', r'\%^',
           r'\(1\|22\)\@<=']


def known(case):
    k = case['k']
    if '\n' in k or k.endswith('ge') or '\x19' in k or 'i\x12=' in k or '|s/' in k:
        return False
    if k.startswith(':') and ('\t' in k or '/\\=' in k):
        return False
    if k.startswith(('/', '?', ':')) and any(item in k for item in UNKNOWN):
        return False
    if k == '\x16jlAX\x1b' and case['t'].startswith('\tab\tcd') and case['c'] == [2, 0]:
        return False
    return k != ':%s/o/0/gc\rynyx\x1bu'


out = [case for case in out if known(case)]
with open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'cases', 'cover.jsonl'), 'w') as file:
    file.write(''.join(json.dumps(case, ensure_ascii=False, separators=(',', ':')) + '\n' for case in out))
print(len(out), 'cases')
