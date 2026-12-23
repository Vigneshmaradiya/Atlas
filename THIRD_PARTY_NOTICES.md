# Third-party notices

Atlas itself is Apache-2.0 (see `LICENSE`). The web app also contains the following third-party material.

## Manrope (font)

`apps/web/src/fonts/Manrope-Variable.woff2`, from the Manrope project (Copyright 2018 The Manrope Project Authors),
licensed under the SIL Open Font License 1.1. The licence text is in `apps/web/src/fonts/Manrope-OFL.txt`.

## Roboto (font)

`crates/platform/email/assets/Roboto-Regular.ttf`, from the Roboto 3 Classic project (Copyright 2011 The Roboto Project Authors),
licensed under the SIL Open Font License 1.1. It is embedded (subset) in the PDFs attached to e-mails. The licence text is in
`crates/platform/email/assets/Roboto-OFL.txt`.

## Magic UI (components)

Files in `apps/web/src/components/magicui/` are copied from the Magic UI registry
(https://github.com/magicuidesign/magicui, `apps/www/public/r/<name>.json`). The code is unchanged except that hard-coded colours
were replaced by Atlas design tokens (see ADR 0031). They need the npm package `motion` (MIT).

```
MIT License

Copyright (c) Magic UI

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```
