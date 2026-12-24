Utatane（うたた寝）
https://github.com/Soki0909/Utatane

始め方
  1. フォルダごと、好きな場所に置く（2 つの exe は同じフォルダに置いたままにする）。
  2. utatane.exe を開く。画面は出ず、通知領域に鳥のアイコンが出る。
  3. アイコンを押すと、窓が開く。

  署名のない exe なので、Windows が警告を出すことがある。

要るもの
  Windows 11（x64）、WebView2（Windows 11 には初めから入っている）
  使いたい CLI: Claude Code、Codex、Antigravity（どれか 1 つでもよい）

サインイン時に始める
  Win+R で shell:startup を開き、utatane.exe のショートカットを置く。

更新する
  アイコンを右クリックして終了し、2 つの exe を入れ替えて、また開く。
  終了すると、作業中のエージェントは止まる。会話は残る。

やめる
  アイコンを右クリックして終了し、フォルダを消す。
  データは %LOCALAPPDATA%\utatane に残る。その中の conversations は会話の控えなので、
  要らないと確かめてから消す。

作者が自分用に作ったもので、動作の保証もサポートもない。使いたい人はご自由に。
