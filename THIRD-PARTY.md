# 同梱しているもの

Utatane 自身は Apache-2.0（[LICENSE](LICENSE)）。次のものは、それぞれのライセンスに従う。

| もの | ある場所 | ライセンス |
|---|---|---|
| [xterm.js](https://github.com/xtermjs/xterm.js) 6 と addon-fit | `assets/*.gz`。`utatane.exe` に組み込む | MIT（[LICENSE.xterm](assets/LICENSE.xterm)） |
| xterm.js に含まれる [Visual Studio Code](https://github.com/microsoft/vscode) の一部 | 同上 | MIT（[vscode.txt](licenses/vscode.txt)） |
| Microsoft Edge WebView2 SDK の読み込み部 | `utatane-window.exe` に組み込まれる | BSD 形式（[webview2-sdk.txt](licenses/webview2-sdk.txt)） |
| [webview2-com](https://github.com/wravery/webview2-rs) | 同上 | MIT（[webview2-com.txt](licenses/webview2-com.txt)。クレートに本文がないため、ここに置く） |
| ほかの Rust のクレートと標準ライブラリ | 両方の exe に組み込まれる | MIT、Apache-2.0、BSD など |

ビルドした exe を人に渡すときは、これらの表示も一緒に渡す。`tools/pack.ps1` は、全クレートの表示を集めた `THIRD-PARTY.txt` を作り、zip に入れる。

[swe-mux](https://github.com/jatoran/swe-mux)（Apache-2.0）は、機能を考えるときに参考にした。コードと素材は使っていない。
