# Third-party software in OpenConnect UI

OpenConnect UI ships its own copy of [OpenConnect](https://www.infradead.org/openconnect/) and the
libraries it loads, in `Contents/Helpers/openconnect/` (`bin/openconnect`, `lib/*.dylib`,
`etc/vpnc-script`, `etc/vpnc-wrapper`, `etc/gnutls-config`). They are taken from Homebrew's builds on the build
machine with three changes: each library's install name and load commands are rewritten to
`@loader_path/…` (with `install_name_tool`); the compiled-in paths marked `patch` in
`packaging/bundled-paths.txt` (p11-kit's configuration and module paths, gnutls' `pkcs11.conf`,
CA file and priority file, openconnect's default vpnc-script) are overwritten in place with `/System/ocui-none`, a path that
does not exist, which has the effect of building with those paths set to it; and each file is
re-signed. The table below lists every bundled file, its component, version and licence, and
where its source code is.
The licence texts are in each component's source archive.

## Dynamic linking and replacing a library

openconnect and every library are separate, dynamically linked files (ADR
[0014](https://github.com/ofsazib/openconnect-ui/blob/main/docs/01-technical-specs/01-architecture/decisions/0014-ship-lgpl-openconnect-dynamically-linked.md)).
To use a modified version of an LGPL library, build it for the same architecture, replace the
file of the same name in `Contents/Helpers/openconnect/lib/` (or `bin/openconnect`), re-sign the
app ad-hoc (`codesign --force --deep --sign - "OpenConnect UI.app"`), and reinstall the Helper:
the install copies the files into `/Library/PrivilegedHelperTools/<bundle id>/openconnect/` and
records their SHA-256 in its manifest, which the Helper checks before each run. A file replaced
this way is installed as it is: the path overwrite above is applied only by the bundle step.

## Fonts

The Agent binary (`Contents/MacOS/agent`) embeds these fonts (task 045, ADR
[0019](https://github.com/ofsazib/openconnect-ui/blob/main/docs/01-technical-specs/01-architecture/decisions/0019-bundle-the-inter-font.md);
egui's own fonts, ADR
[0004](https://github.com/ofsazib/openconnect-ui/blob/main/docs/01-technical-specs/01-architecture/decisions/0004-egui-default-fonts-licence.md)).

| Font file | Font | Version | Licence | Source |
| --- | --- | --- | --- | --- |
| inter-regular.ttf | Inter Regular (subset) | 4.1 | OFL-1.1 | https://github.com/rsms/inter/releases/tag/v4.1 |
| inter-semibold.ttf | Inter SemiBold (subset) | 4.1 | OFL-1.1 | https://github.com/rsms/inter/releases/tag/v4.1 |
| icons.ttf | emoji-icon-font (subset) | as in epaint_default_fonts 0.37.0 | MIT | https://github.com/jslegers/emoji-icon-font |
| Ubuntu-Light, Hack, NotoEmoji, emoji-icon-font (egui's default fonts) | epaint_default_fonts | 0.37.0 | OFL-1.1, Ubuntu-font-1.0, MIT | https://crates.io/crates/epaint_default_fonts |

### Inter: copyright and licence

```text
Copyright (c) 2016 The Inter Project Authors (https://github.com/rsms/inter)

This Font Software is licensed under the SIL Open Font License, Version 1.1.
This license is copied below, and is also available with a FAQ at:
http://scripts.sil.org/OFL

-----------------------------------------------------------
SIL OPEN FONT LICENSE Version 1.1 - 26 February 2007
-----------------------------------------------------------

PREAMBLE
The goals of the Open Font License (OFL) are to stimulate worldwide
development of collaborative font projects, to support the font creation
efforts of academic and linguistic communities, and to provide a free and
open framework in which fonts may be shared and improved in partnership
with others.

The OFL allows the licensed fonts to be used, studied, modified and
redistributed freely as long as they are not sold by themselves. The
fonts, including any derivative works, can be bundled, embedded,
redistributed and/or sold with any software provided that any reserved
names are not used by derivative works. The fonts and derivatives,
however, cannot be released under any other type of license. The
requirement for fonts to remain under this license does not apply
to any document created using the fonts or their derivatives.

DEFINITIONS
"Font Software" refers to the set of files released by the Copyright
Holder(s) under this license and clearly marked as such. This may
include source files, build scripts and documentation.

"Reserved Font Name" refers to any names specified as such after the
copyright statement(s).

"Original Version" refers to the collection of Font Software components as
distributed by the Copyright Holder(s).

"Modified Version" refers to any derivative made by adding to, deleting,
or substituting -- in part or in whole -- any of the components of the
Original Version, by changing formats or by porting the Font Software to a
new environment.

"Author" refers to any designer, engineer, programmer, technical
writer or other person who contributed to the Font Software.

PERMISSION AND CONDITIONS
Permission is hereby granted, free of charge, to any person obtaining
a copy of the Font Software, to use, study, copy, merge, embed, modify,
redistribute, and sell modified and unmodified copies of the Font
Software, subject to the following conditions:

1) Neither the Font Software nor any of its individual components,
in Original or Modified Versions, may be sold by itself.

2) Original or Modified Versions of the Font Software may be bundled,
redistributed and/or sold with any software, provided that each copy
contains the above copyright notice and this license. These can be
included either as stand-alone text files, human-readable headers or
in the appropriate machine-readable metadata fields within text or
binary files as long as those fields can be easily viewed by the user.

3) No Modified Version of the Font Software may use the Reserved Font
Name(s) unless explicit written permission is granted by the corresponding
Copyright Holder. This restriction only applies to the primary font name as
presented to the users.

4) The name(s) of the Copyright Holder(s) or the Author(s) of the Font
Software shall not be used to promote, endorse or advertise any
Modified Version, except to acknowledge the contribution(s) of the
Copyright Holder(s) and the Author(s) or with their explicit written
permission.

5) The Font Software, modified or unmodified, in part or in whole,
must be distributed entirely under this license, and must not be
distributed under any other license. The requirement for fonts to
remain under this license does not apply to any document created
using the Font Software.

TERMINATION
This license becomes null and void if any of the above conditions are
not met.

DISCLAIMER
THE FONT SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND,
EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO ANY WARRANTIES OF
MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT
OF COPYRIGHT, PATENT, TRADEMARK, OR OTHER RIGHT. IN NO EVENT SHALL THE
COPYRIGHT HOLDER BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY,
INCLUDING ANY GENERAL, SPECIAL, INDIRECT, INCIDENTAL, OR CONSEQUENTIAL
DAMAGES, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING
FROM, OUT OF THE USE OR INABILITY TO USE THE FONT SOFTWARE OR FROM
OTHER DEALINGS IN THE FONT SOFTWARE.
```

### emoji-icon-font: licence

```text
MIT License

Copyright (c) 2014 John Slegers

Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
```

## Written offer

For three years after each release, the maintainers of OpenConnect UI will give anyone who asks
the complete corresponding source code of every LGPL- or GPL-licensed component listed below,
in the exact version shipped, for no more than the cost of providing it. Ask through the issues of
<https://github.com/ofsazib/openconnect-ui>. The source archives named in the table are the ones
the bundled builds were made from.

## Bundled files

| File | Component | Version | Licence | Source |
| --- | --- | --- | --- | --- |
