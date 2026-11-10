# Third-party notices · 제3자 고지

porchr-ui is licensed under the Apache License 2.0 ([LICENSE](LICENSE)). It contains code taken from the projects below, under their licenses.

porchr-ui는 Apache-2.0([LICENSE](LICENSE))이다. 아래 프로젝트에서 가져온 코드가 들어 있고, 그 부분은 그 프로젝트의 라이선스를 따른다.

## Neovim and Vim

Source: [Neovim](https://github.com/neovim/neovim) 0.11.0. Copyright Neovim contributors; the parts inherited from [Vim](https://github.com/vim/vim) are Copyright Bram Moolenaar and the Vim contributors.

- **`src/block.rs`** (block visual, `Ctrl+v`): a translation into Rust, with changes, of the blockwise parts of Neovim's `src/nvim/ops.c`: `block_prep` (`prep`), the blockwise yank of `op_yank_reg`·`yank_copy_line` (`yank`), `op_delete` (`delete`), `op_replace` (`replace`), `op_tilde` (`tilde`), `shift_block` (`shift`), `block_insert` (`insert_rest`), `op_change` (`change_rest`), `do_put` (`put`) and `get_op_vcol` (`block_of`), with small helpers modeled on `getvvcol`, `coladvance` and `getvpos`. Changes: Rust, grapheme clusters instead of bytes, a text buffer instead of Vim's buffer, a screen-row × screen-column block in the read-only conversation pane, and the parts Vim needs for options porchr-ui doesn't have (virtualedit, `'linebreak'`, multiple windows) left out.
- **`src/edit.rs`** (`CLASSES`, the character classes used for word motions): the table of Unicode ranges from `utf_class` in Neovim's `src/nvim/mbyte.c`, with one range split (`0x2060..0x27ff` → `0x2060..0x206f`, emoji are classed separately).

`block.rs`는 Neovim `ops.c`의 블록 연산을, `edit.rs`의 `CLASSES`는 `mbyte.c` `utf_class`의 표를 Rust로 옮기고 고친 것이다. 고친 것과 원본의 차이는 위 영어 줄에 있다. 이 부분의 소스는 이 저장소에 공개돼 있고, 연락은 이 저장소의 이슈(https://github.com/porchr/porchr-ui/issues)로 한다.

Neovim's license statement: "Neovim is licensed under the terms of the Apache 2.0 license, except for parts of Neovim that were contributed under the Vim license." The parts above come from code Vim contributed, so the Vim license below applies to them; where Neovim changed them, the Apache License 2.0 (the same text as [LICENSE](LICENSE)) applies too.

The source of these parts, with the changes, is published in this repository. Contact: https://github.com/porchr/porchr-ui/issues

The Vim license, as included in Neovim's `LICENSE.txt` (unmodified):

```
VIM LICENSE

I)  There are no restrictions on distributing unmodified copies of Vim except
    that they must include this license text.  You can also distribute
    unmodified parts of Vim, likewise unrestricted except that they must
    include this license text.  You are also allowed to include executables
    that you made from the unmodified Vim sources, plus your own usage
    examples and Vim scripts.

II) It is allowed to distribute a modified (or extended) version of Vim,
    including executables and/or source code, when the following four
    conditions are met:
    1) This license text must be included unmodified.
    2) The modified Vim must be distributed in one of the following five ways:
       a) If you make changes to Vim yourself, you must clearly describe in
	  the distribution how to contact you.  When the maintainer asks you
	  (in any way) for a copy of the modified Vim you distributed, you
	  must make your changes, including source code, available to the
	  maintainer without fee.  The maintainer reserves the right to
	  include your changes in the official version of Vim.  What the
	  maintainer will do with your changes and under what license they
	  will be distributed is negotiable.  If there has been no negotiation
	  then this license, or a later version, also applies to your changes.
	  The current maintainers are listed here: https://github.com/orgs/vim/people.
	  If this changes it will be announced in appropriate places (most likely
	  vim.sf.net, www.vim.org and/or comp.editors).  When it is completely
	  impossible to contact the maintainer, the obligation to send him
	  your changes ceases.  Once the maintainer has confirmed that he has
	  received your changes they will not have to be sent again.
       b) If you have received a modified Vim that was distributed as
	  mentioned under a) you are allowed to further distribute it
	  unmodified, as mentioned at I).  If you make additional changes the
	  text under a) applies to those changes.
       c) Provide all the changes, including source code, with every copy of
	  the modified Vim you distribute.  This may be done in the form of a
	  context diff.  You can choose what license to use for new code you
	  add.  The changes and their license must not restrict others from
	  making their own changes to the official version of Vim.
       d) When you have a modified Vim which includes changes as mentioned
	  under c), you can distribute it without the source code for the
	  changes if the following three conditions are met:
	  - The license that applies to the changes permits you to distribute
	    the changes to the Vim maintainer without fee or restriction, and
	    permits the Vim maintainer to include the changes in the official
	    version of Vim without fee or restriction.
	  - You keep the changes for at least three years after last
	    distributing the corresponding modified Vim.  When the maintainer
	    or someone who you distributed the modified Vim to asks you (in
	    any way) for the changes within this period, you must make them
	    available to him.
	  - You clearly describe in the distribution how to contact you.  This
	    contact information must remain valid for at least three years
	    after last distributing the corresponding modified Vim, or as long
	    as possible.
       e) When the GNU General Public License (GPL) applies to the changes,
	  you can distribute the modified Vim under the GNU GPL version 2 or
	  any later version.
    3) A message must be added, at least in the output of the ":version"
       command and in the intro screen, such that the user of the modified Vim
       is able to see that it was modified.  When distributing as mentioned
       under 2)e) adding the message is only required for as far as this does
       not conflict with the license used for the changes.
    4) The contact information as required under 2)a) and 2)d) must not be
       removed or changed, except that the person himself can make
       corrections.

III) If you distribute a modified version of Vim, you are encouraged to use
     the Vim license for your changes and make them available to the
     maintainer, including the source code.  The preferred way to do this is
     by e-mail or by uploading the files to a server and e-mailing the URL.
     If the number of changes is small (e.g., a modified Makefile) e-mailing a
     context diff will do.  The e-mail address to be used is
     <maintainer@vim.org>

IV)  It is not allowed to remove this license from the distribution of the Vim
     sources, parts of it or from a modified version.  You may use this
     license for previous Vim releases instead of the license that they came
     with, at your option.

```

## crossterm

`vendor/crossterm/` is [crossterm](https://github.com/crossterm-rs/crossterm) 0.28.1 with one change, described in [`vendor/crossterm/PORCHR.md`](vendor/crossterm/PORCHR.md). MIT license: [`vendor/crossterm/LICENSE`](vendor/crossterm/LICENSE).

`vendor/crossterm/`은 crossterm 0.28.1에 한 곳을 고친 판이다 (MIT, 라이선스는 `vendor/crossterm/LICENSE`).
