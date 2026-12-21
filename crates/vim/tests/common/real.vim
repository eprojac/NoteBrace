" Answers cases with the real Vim: reads one case in a line of JSON from $CASES, and writes what came of
" it to $ANSWERS. Nothing of the person's settings is read, and no other file is written.
set nocompatible encoding=utf-8 nowrite nomore noswapfile viminfo= shortmess=aoOtTWAcFI belloff=all
set backspace=indent,eol,start nrformats=bin,hex wrapscan laststatus=0 nomodeline noshowmode noshowcmd noruler
set notimeout nottimeout lines=24 columns=200
" No terminal answers here, so that Escape and a bracket are two keys.
set t_RV= t_u7= t_RB= t_RF= t_RS=
" On a Mac it comes with a few mappings of its own.
mapclear | mapclear!
" Keys that are not known here mean nothing there either. This key is none of a command, so that it ends one.
for s:key in ['<C-E>', '<C-G>', '<C-K>', '<C-L>', '<C-N>', '<C-P>', '<C-T>', '<C-Y>', '(', ')', '+', '-', '_', '<Bar>', 'K', '&', 'Q', '[', ']', 'Z']
  exe 'noremap' s:key '<S-F12>'
endfor
for s:key in ['<C-A>', '<C-X>', '<C-V>', '<C-G>', '<C-K>', '<C-L>', '<C-N>', '<C-P>', '<C-E>', '<C-Y>', '<C-F>', '<C-B>']
  exe 'inoremap' s:key '<Nop>'
endfor
nnoremap U <S-F12>
xnoremap O <S-F12>
onoremap gv <S-F12>
for s:key in map(range(1, 126), 'nr2char(v:val)')
  if index([' ', "\t", "\r", "\n", 'h', 'j', 'k', 'l', 's', 'v', 'c', 'w', "\e", '|', '<'], s:key) < 0 && s:key !~# '\d'
    exe "noremap \<C-W>" .. s:key '<S-F12>'
  endif
endfor
" With this each character is typed for itself, as a person does it.
autocmd InsertCharPre * let s:typing = 1
let s:keys = {}
for [s:code, s:name] in [[0xf700, "\<Up>"], [0xf701, "\<Down>"], [0xf702, "\<Left>"], [0xf703, "\<Right>"], [0xf728, "\<Del>"], [0xf729, "\<Home>"], [0xf72b, "\<End>"], [0xf72c, "\<PageUp>"], [0xf72d, "\<PageDown>"], [0xf7ff, "\<BS>"]]
  let s:keys[nr2char(s:code)] = s:name
endfor

func! s:Reg(name)
  return [getreg(a:name), getregtype(a:name)]
endfunc

func! Rec()
  let s:got = {'t': getline(1, '$'), 'c': getpos('.')[1:2], 'm': mode(1)}
  let s:got.c[1] -= 1
  let s:got.r = map(['"', '0', 'a'], {_, name -> s:Reg(name)})
  let s:got.k = [getpos("'[")[1:2], getpos("']")[1:2]]
  if mode() ==# 'c'
    let s:got.l = getcmdtype() .. getcmdline()
  endif
  let s:got.v = getpos('v')[1:2]
  let s:got.u = undotree().seq_last
endfunc

func! s:Run(case)
  silent! %bwipe!
  for name in split('abcdefghijklmnopqrstuvwxyz0123456789-', '\zs')
    " An empty one keeps the kind it had.
    call setreg(name, '', 'v')
    call setreg(name, [], 'v')
  endfor
  let @/ = ''
  call setcharsearch({'char': ''})
  set scroll=0 noignorecase nosmartcase nohlsearch noincsearch tabstop=4 shiftwidth=4 noexpandtab noautoindent softtabstop=0
  if !empty(get(a:case, 'o', ''))
    exe 'set ' .. a:case.o
  endif
  set write
  call writefile(empty(a:case.t) ? [] : split(a:case.t, "\n", 1), $ANSWERS)
  set nowrite
  silent! edit! $ANSWERS
  silent! delmarks A-Z0-9[]<>."^
  clearjumps
  if has_key(a:case, 'cms')
    let &commentstring = a:case.cms
  endif
  call cursor(a:case.c[0], a:case.c[1] + 1)
  normal! zz
  let s:got = {}
  let keys = substitute(a:case.k, "[\uf700-\uf7ff]", {m -> s:keys[m[0]]}, 'g')
  let s:typed = keys .. "\<Cmd>call Rec()\<CR>"
  " This does not stop for a second to show each message.
  call assert_fails("call feedkeys(s:typed, 'tx')")
  let v:errors = []
  return s:got
endfunc

if !empty($COMMENTS)
  packadd comment
endif
let s:answers = []
for s:line in readfile($CASES)
  let s:got = {}
  let s:answer = s:Run(json_decode(s:line))
  call add(s:answers, json_encode(s:answer))
endfor
set write
call writefile(s:answers, $ANSWERS)
qall!
